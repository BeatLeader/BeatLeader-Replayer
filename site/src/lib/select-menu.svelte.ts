// The page's own dropdown list for every select.settingSelect, inside the panel holding it or over the page.
import { flushSync, mount, unmount } from "svelte";
import {
  focusOpensPicker,
  isolateControlKeys,
  menuSelect,
  pickOption,
  stepSelect,
} from "./controls.ts";
import SelectMenuList from "./SelectMenu.svelte";

interface MenuOption {
  index: number;
  option: HTMLOptionElement;
  text: string;
  title: string;
  disabled: boolean;
  selected: boolean;
  inGroup: boolean;
}

type MenuRow = { group: string } | MenuOption;

export class SelectMenu {
  // the list's rows: group labels and options, as the select holds them
  rows = $state.raw<MenuRow[]>([]);
  // the option the keys move (an index into `options`)
  active = $state(-1);
  label = $state("");
  // over the page (fixed) or inside the panel holding the select (absolute)
  fixed = $state(false);
  // the select the list is open for
  select: HTMLSelectElement | null = null;
  options: MenuOption[] = [];
  // SelectMenu.svelte's elements
  list: HTMLDivElement | null = null;
  optionElements: (HTMLDivElement | null)[] = [];
  #view: ReturnType<typeof mount> | null = null;
  #host: Element = document.body;
  #refocus = false;
  #observer: MutationObserver | null = null;
  #raf = 0;
  #typed = "";
  #typedAt = 0;
  readonly #focusOpensPicker = focusOpensPicker();

  constructor() {
    document.addEventListener("mousedown", (e) => this.#down(e), true);
    document.addEventListener("touchend", (e) => this.#touch(e), {
      capture: true,
      passive: false,
    });
    document.addEventListener("keydown", (e) => this.#key(e), true);
    document.addEventListener(
      "pointerdown",
      (event) => {
        if (
          this.select &&
          !this.list!.contains(event.target as Node) &&
          !this.select.contains(event.target as Node)
        )
          this.close();
      },
      true,
    );
    document.addEventListener(
      "scroll",
      (event) =>
        this.select &&
        !this.list!.contains(event.target as Node) &&
        this.close(),
      true,
    );
    window.addEventListener("resize", () => this.close());
    window.addEventListener("blur", () => this.close());
  }

  // The select takes the focus (its keys then move the list) unless that would open the system picker too.
  #down(event: MouseEvent) {
    if (event.button !== 0) return;
    const select = menuSelect(event.target);
    if (!select) return;
    event.preventDefault();
    if (!this.#focusOpensPicker) select.focus({ preventScroll: true });
    if (this.select === select) this.close();
    else this.open(select);
  }

  // A tap cancels the native picker (the mouse events and click after the touch) and never focuses the select: on iOS
  // a focus inside the touch's handler shows the system picker over the page's list.
  #touch(event: TouchEvent) {
    const select = menuSelect(event.target);
    if (!select || !event.cancelable) return;
    event.preventDefault();
    if (this.select === select) this.close();
    else this.open(select);
  }

  #key(event: KeyboardEvent) {
    const select = this.select;
    // an open list takes the select's keys, or the page's while nothing has the focus (a tap's list leaves it)
    if (
      select &&
      (event.target === select ||
        event.target === document.body ||
        event.target === document.documentElement)
    ) {
      const key = event.key;
      let handled = true;
      if (key === "ArrowDown") this.move(1);
      else if (key === "ArrowUp") this.move(-1);
      else if (key === "PageDown") this.move(8);
      else if (key === "PageUp") this.move(-8);
      else if (key === "Home") this.move(-Infinity);
      else if (key === "End") this.move(Infinity);
      else if (key === "Enter" || key === " ") this.choose(this.active);
      else if (key === "Escape") this.close();
      else if (key === "Tab") {
        this.close();
        handled = false;
      } else if (
        key.length === 1 &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey
      )
        this.#typeAhead(key);
      else handled = false;
      if (handled) {
        event.preventDefault();
        event.stopPropagation();
      }
      return;
    }
    const target = menuSelect(event.target);
    if (!target || event.ctrlKey || event.metaKey) return;
    if (
      event.key === " " ||
      event.key === "Enter" ||
      event.key === "F4" ||
      (event.altKey && (event.key === "ArrowDown" || event.key === "ArrowUp"))
    ) {
      event.preventDefault();
      this.open(target);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      // closed: one option per press (the browsers differ)
      event.preventDefault();
      stepSelect(target, event.key === "ArrowDown" ? 1 : -1, false);
    }
  }

  open(select: HTMLSelectElement) {
    this.close();
    this.select = select;
    // a pick gives the focus back only when the select had it: on iOS a focus there would open the system picker
    this.#refocus = document.activeElement === select;
    this.#host =
      select.closest("#settingsContainer, #playlistPanel") || document.body;
    this.label = select.getAttribute("aria-label") || select.title;
    this.fixed = this.#host === document.body;
    this.#read();
    this.#view = mount(SelectMenuList, {
      target: this.#host,
      props: { menu: this },
    });
    flushSync();
    select.setAttribute("aria-expanded", "true");
    select.setAttribute("aria-controls", "selectMenu");
    this.#place();
    this.#scrollToActive();
    // options may arrive later (the color presets load on first use)
    this.#observer = new MutationObserver(() => {
      this.#read();
      flushSync();
      this.#place();
    });
    this.#observer.observe(select, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    const watch = () => {
      if (!this.select) return;
      if (!select.isConnected || !select.getClientRects().length)
        return this.close();
      this.#place();
      this.#raf = requestAnimationFrame(watch);
    };
    this.#raf = requestAnimationFrame(watch);
  }

  close() {
    const select = this.select;
    if (!select) return;
    cancelAnimationFrame(this.#raf);
    if (this.#observer) this.#observer.disconnect();
    select.setAttribute("aria-expanded", "false");
    select.removeAttribute("aria-activedescendant");
    if (this.#view) unmount(this.#view);
    this.#view = null;
    this.select = null;
    this.list = null;
    this.options = [];
    this.rows = [];
  }

  // The select's groups and options, the active one its selected option
  #read() {
    const select = this.select!;
    const rows: MenuRow[] = [];
    const options: MenuOption[] = [];
    const add = (element: HTMLOptionElement, inGroup: boolean) => {
      if (element.hidden) return;
      const option: MenuOption = {
        index: options.length,
        option: element,
        text: element.textContent || "",
        title: element.title,
        disabled: element.disabled,
        selected: element.value === select.value,
        inGroup,
      };
      options.push(option);
      rows.push(option);
    };
    for (const child of select.children) {
      if (child.tagName === "OPTGROUP") {
        rows.push({ group: (child as HTMLOptGroupElement).label });
        for (const element of child.children)
          add(element as HTMLOptionElement, true);
      } else if (child.tagName === "OPTION")
        add(child as HTMLOptionElement, false);
    }
    this.options = options;
    this.rows = rows;
    this.setActive(
      Math.max(
        0,
        options.findIndex((row) => row.option.value === select.value),
      ),
      false,
    );
  }

  setActive(index: number, scroll = true) {
    if (!this.options.length) return;
    this.active = Math.max(0, Math.min(this.options.length - 1, index));
    this.select!.setAttribute(
      "aria-activedescendant",
      "selectMenuOption" + this.active,
    );
    if (scroll) this.#scrollToActive();
  }

  #scrollToActive() {
    const el = this.optionElements[this.active];
    const list = this.list;
    if (!el || !list) return;
    if (el.offsetTop < list.scrollTop) list.scrollTop = el.offsetTop - 4;
    else if (
      el.offsetTop + el.offsetHeight >
      list.scrollTop + list.clientHeight
    )
      list.scrollTop = el.offsetTop + el.offsetHeight - list.clientHeight + 4;
  }

  move(delta: number) {
    const count = this.options.length;
    if (!count) return;
    let index =
      delta === -Infinity ? -1 : delta === Infinity ? count : this.active;
    const direction = delta > 0 ? 1 : -1;
    let steps = Number.isFinite(delta) ? Math.abs(delta) : 1;
    let last = this.active;
    while (steps > 0) {
      index += direction;
      if (index < 0 || index >= count) break;
      if (!this.options[index].option.disabled) {
        last = index;
        steps--;
      }
    }
    this.setActive(last);
  }

  #typeAhead(char: string) {
    const now = performance.now();
    this.#typed =
      now - this.#typedAt < 700
        ? this.#typed + char.toLowerCase()
        : char.toLowerCase();
    this.#typedAt = now;
    const count = this.options.length;
    const start = this.#typed.length > 1 ? this.active : this.active + 1;
    for (let offset = 0; offset < count; offset++) {
      const index = (start + offset) % count;
      const row = this.options[index];
      if (
        !row.option.disabled &&
        (row.option.textContent || "")
          .trim()
          .toLowerCase()
          .startsWith(this.#typed)
      )
        return this.setActive(index);
    }
  }

  // `pointer`: a click or tap. Inside [data-pick-returns-focus] the select then gives the focus up, so the page's
  // shortcuts work at once (its type-ahead would take their keys); a key pick keeps it.
  choose(index: number, pointer = false) {
    const row = this.options[index];
    const select = this.select;
    if (!row || row.option.disabled || !select) return;
    const refocus = this.#refocus;
    this.close();
    if (pointer && select.closest("[data-pick-returns-focus]")) select.blur();
    else if (refocus) select.focus({ preventScroll: true });
    pickOption(select, row.option.value);
  }

  // Under the select (above when there is more room), inside the panel holding it or the viewport, right edges aligned.
  #place() {
    const select = this.select!;
    const list = this.list!;
    const anchor = select.getBoundingClientRect();
    const body = this.fixed;
    const bounds = body
      ? {
          left: 0,
          top: 0,
          right: innerWidth,
          bottom: innerHeight,
          width: innerWidth,
        }
      : this.#host.getBoundingClientRect();
    const margin = 6;
    list.style.minWidth = Math.round(anchor.width) + "px";
    list.style.maxWidth = Math.max(120, bounds.width - 2 * margin) + "px";
    // scrollHeight holds the content's height under a max-height too; resetting max-height here (place() runs every
    // frame) would clamp the list's scroll to the top
    const natural = list.scrollHeight + 2;
    const below = bounds.bottom - margin - anchor.bottom - 4;
    const above = anchor.top - 4 - (bounds.top + margin);
    const down = below >= Math.min(natural, 180) || below >= above;
    const maxHeight = Math.max(60, Math.min(340, down ? below : above));
    list.style.maxHeight = maxHeight + "px";
    const height = Math.min(natural, maxHeight);
    const width = list.offsetWidth;
    let left = Math.max(
      bounds.left + margin,
      Math.min(bounds.right - margin - width, anchor.right - width),
    );
    let top = down ? anchor.bottom + 4 : anchor.top - 4 - height;
    if (!body) {
      left -= bounds.left + this.#host.clientLeft;
      top -= bounds.top + this.#host.clientTop;
    }
    list.style.left = Math.round(left) + "px";
    list.style.top = Math.round(top) + "px";
  }
}

// The page's controls: their keys isolated from the player's shortcuts, the page's list for their selects.
export function setupControls() {
  isolateControlKeys();
  new SelectMenu();
}
