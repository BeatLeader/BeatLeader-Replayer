import type { NoteLink } from "../types.ts";

const GAP_MS = 150;
const SHOWN_MS = 1500;
const WITH_LINK_MS = 8000;
const WITH_NOTE_MS = 6000;

// The latest only, with a GAP_MS gap when one replaces another.
export class HotkeyNotification {
  visible = $state(false);
  icon = $state("");
  text = $state("");
  link = $state<NoteLink | null>(null);
  note = $state<string | null>(null);
  // shown, or in the gap before the next one
  showing = false;
  // a note shows: it goes at the first tap or click anywhere
  noted = false;
  readonly #changed: () => void;
  #timeout: ReturnType<typeof setTimeout> | undefined;

  constructor(changed: () => void) {
    this.#changed = changed;
  }

  show(
    text: string,
    icon: string,
    link: NoteLink | null = null,
    note: string | null = null,
  ): void {
    const display = () => {
      this.showing = true;
      Object.assign(this, {
        icon,
        text,
        link,
        note: note || null,
        noted: !!note,
        visible: true,
      });
      clearTimeout(this.#timeout);
      this.#changed();
      this.#timeout = setTimeout(
        () => {
          this.visible = false;
          this.showing = false;
          this.noted = false;
          this.#changed();
        },
        link ? WITH_LINK_MS : note ? WITH_NOTE_MS : SHOWN_MS,
      );
    };
    if (this.showing) {
      clearTimeout(this.#timeout);
      this.visible = false;
      this.#changed();
      setTimeout(display, GAP_MS);
    } else {
      display();
    }
  }

  hide(): void {
    if (!this.showing) return;
    clearTimeout(this.#timeout);
    this.visible = false;
    this.showing = false;
    this.noted = false;
    this.#changed();
  }
}
