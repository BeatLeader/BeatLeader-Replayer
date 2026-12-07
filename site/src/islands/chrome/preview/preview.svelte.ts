// The map preview's difficulty chip and picker, and the Notes toggle (Auto-cut, Pass-through, Zen Mode).
import { flushSync, mount } from "svelte";
import {
  difficultyName,
  pickerColumns,
  type DifficultySet,
} from "../../../app/chrome/difficulties.ts";
import { characteristic_icon } from "../../../app/pkg/bsr_web.js";
import PreviewNotes from "./PreviewNotes.svelte";
import PreviewPicker from "./PreviewPicker.svelte";
import type { Ui } from "../ui/ui.svelte.ts";

export type NotesChoice = "cut" | "pass" | "zen";

interface PreviewActions {
  difficulty(mode: string, difficulty: string): void;
  notes(choice: NotesChoice): void;
  notesChoice(): NotesChoice;
}

export interface Pick {
  characteristic: string;
  difficulty: string;
  // the URL named it
  requested?: boolean;
}

// ~104 px a column, 300-520 px
const COLUMN_W = 104;

export class PreviewUi {
  // a map preview loads (else a replay)
  active = $state(false);
  sets = $state<DifficultySet[] | null>(null);
  pick = $state<Pick | null>(null);
  // the chip's difficulty line
  text = $state("");
  // the chip's characteristic (its icon), null: none yet
  badge = $state<string | null>(null);
  pickerOpen = $state(false);
  pickerWidth = $state(0);
  pickerLeft = $state(0);
  choice = $state<NotesChoice | null>(null);
  readonly columns = $derived(pickerColumns(this.sets));

  // the chip's elements and the picker's
  chip: HTMLElement | null = null;
  button: HTMLButtonElement | null = null;
  picker: HTMLElement | null = null;
  readonly #ui: Ui;
  readonly #actions: PreviewActions;
  readonly #stream: boolean;

  constructor(
    ui: Ui,
    actions: PreviewActions,
    { stream = false }: { stream?: boolean } = {},
  ) {
    this.#ui = ui;
    this.#actions = actions;
    this.#stream = stream;
    ui.preview = this;
    mount(PreviewNotes, {
      target: document.getElementById("mapViewNotesRow")!,
      props: { preview: this },
    });
    mount(PreviewPicker, {
      target: document.body,
      props: { preview: this, icons: ui.icons },
    });
    document.addEventListener("pointerdown", (event) => {
      const target = event.target as Node;
      if (
        this.pickerOpen &&
        !this.picker?.contains(target) &&
        !this.chip?.contains(target)
      )
        this.open(false);
    });
    window.addEventListener("resize", () => this.pickerOpen && this.#place());
    flushSync();
  }

  // `on`: a map preview loads (else a replay); `mapView`: the load is in the map view (a preview, or a replay opened
  // from its leaderboard).
  load(on: boolean, mapView = on): void {
    this.active = !!on;
    document.body.classList.toggle("previewMode", this.active);
    document.body.classList.toggle("mapViewReplay", !this.active && !!mapView);
    this.#ui.setMapViewTab(!!mapView);
    this.sets = null;
    this.pick = null;
    this.text = "";
    this.badge = null;
    this.open(false);
    this.renderToggle();
  }

  map(info: { difficulty?: string; mode?: string }): void {
    if (info.difficulty && !this.pick)
      this.text = difficultyName(info.difficulty);
    if (info.mode && !this.pick) this.badge = info.mode;
  }

  difficulties(sets: DifficultySet[], pick: Pick): void {
    this.sets = sets;
    this.pick = pick;
    this.text = `${difficultyName(pick.difficulty)}${sets.length > 1 || pick.characteristic !== "Standard" ? " · " + pick.characteristic : ""}`;
    this.badge = pick.characteristic;
    if (!pick.requested && !this.#stream) this.open(true);
  }

  // The Notes row's choice as the page has it now.
  renderToggle(): void {
    this.choice = this.#actions.notesChoice();
    this.#ui.settingsPanel.setZen(this.choice === "zen");
  }

  setNotes(choice: NotesChoice): void {
    this.#actions.notes(choice);
    this.renderToggle();
  }

  toggle(): void {
    this.open(!this.pickerOpen);
  }

  // a characteristic's icon in any case (BeatLeader's website's, GPL-3.0 as that repository), null: the cube
  icon(characteristic: string | null): string | null {
    const file = characteristic_icon(characteristic || "");
    return file === undefined ? null : `assets/characteristics/${file}.svg`;
  }

  isPicked(characteristic: string, difficulty: string): boolean {
    return (
      !!this.pick &&
      this.pick.characteristic === characteristic &&
      this.pick.difficulty === difficulty
    );
  }

  choose(characteristic: string, difficulty: string): void {
    this.open(false);
    if (this.isPicked(characteristic, difficulty)) return;
    this.#actions.difficulty(characteristic, difficulty);
  }

  // Esc in the picker
  escape(): void {
    this.open(false);
    this.button?.focus();
  }

  open(on: boolean): void {
    if (on && !(this.sets && this.sets.length)) on = false;
    this.pickerOpen = on;
    if (!on) return;
    this.#place();
    flushSync();
    const current =
      this.picker?.querySelector<HTMLElement>(".previewDiff.on") ||
      this.picker?.querySelector<HTMLElement>("button");
    current?.focus({ preventScroll: true });
  }

  // At the chip's left, inside the viewport (the vertical placement is ui.css's).
  #place() {
    const chip = this.chip!.getBoundingClientRect();
    const width = Math.min(
      Math.max(300, 26 + (this.columns.length || 3) * COLUMN_W),
      520,
      window.innerWidth - 16,
    );
    this.pickerWidth = width;
    this.pickerLeft = Math.max(
      8,
      Math.min(chip.width > 0 ? chip.left : 16, window.innerWidth - width - 8),
    );
  }
}
