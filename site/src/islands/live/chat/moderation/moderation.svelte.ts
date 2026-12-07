// The chat's moderation drawer: the chat's settings, polls, the moderators' tools, the team, timeouts and bans, the log.
import {
  slowLabel,
  type Json,
  type ModDrawerView,
} from "../../../../app/live/shell/index.ts";
import type { ChatPanel } from "../chat-panel.svelte.ts";

const LOG_KEPT = 50;

export class ChatModeration {
  open = $state(false);
  // the drawer shows: hiding the panel hides it, the gear keeps its state
  shown = $state(false);
  view = $state.raw<ModDrawerView | null>(null);
  slowText = $state("");
  // the poll form's instance; 0: none
  pollForm = $state(0);
  #list: Json = null;
  #log: Json[] = [];
  readonly #panel: ChatPanel;

  constructor(panel: ChatPanel) {
    this.#panel = panel;
  }

  toggle() {
    this.open = !this.open;
    this.shown = this.open;
    if (this.open) {
      this.loadList();
      this.draw();
    }
  }

  loadList() {
    this.#panel.socket.command("modList").then(
      (answer) => {
        this.#list = answer;
        if (this.open) this.draw();
      },
      () => {},
    );
  }

  logged(entry: Json) {
    this.#log.unshift(entry);
    this.#log.length = Math.min(this.#log.length, LOG_KEPT);
    if (this.open) this.draw();
  }

  draw() {
    const panel = this.#panel;
    this.view = panel.model.modDrawer(
      this.#list,
      this.#log,
      panel.socket.serverNow(),
    );
    this.slowText = this.view.slow.label;
    panel.tools.draw();
  }

  setting(key: string, on: boolean, box: HTMLInputElement) {
    this.#panel
      .mod("chatSettings", { [key]: box.checked })
      .catch(() => (box.checked = on));
  }

  slowInput(value: string) {
    this.slowText = slowLabel(value);
  }

  slowChange(value: string) {
    this.#panel.mod("chatSettings", { slowMode: +value }).catch(() => {});
  }

  openPollForm() {
    this.pollForm++;
    this.draw();
  }

  createPoll(fields: Record<string, Json>) {
    this.#panel.mod("createPoll", fields).then(
      () => {
        this.pollForm = 0;
        this.draw();
      },
      () => {},
    );
  }
}
