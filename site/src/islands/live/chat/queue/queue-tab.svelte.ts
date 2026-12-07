// The chat panel's Queue tab (PROTOCOL 2.6: the channel's `!bsr` request queue).
import {
  REQUESTED,
  errorText,
  noteCommand,
  notePrompt,
  requestFields,
  type CommandError,
  type Json,
  type QueueItemView,
  type QueueView,
} from "../../../../app/live/shell/index.ts";
import type { ChatPanel } from "../chat-panel.svelte.ts";

export class QueueTab {
  panel: ChatPanel;
  view = $state.raw<QueueView | null>(null);
  // the request box keeps its text across redraws
  key = $state("");
  difficulty = $state("");
  sending = $state(false);
  // the box's last line
  message: { text: string; bad: boolean; at: number } | null = null;
  historyOpen = false;

  constructor(panel: ChatPanel) {
    this.panel = panel;
  }

  draw() {
    this.view = this.panel.model.queueView(
      this.historyOpen,
      this.message,
      Date.now(),
    );
  }

  // a refusal shows under the box
  act(action: string, fields: Record<string, Json> = {}): Promise<Json> {
    return this.panel.socket.command(action, fields).then(
      (r) => r,
      (e: CommandError) => {
        this.say(errorText(e, this.panel.live.name), true);
        throw e;
      },
    );
  }

  say(text: string, bad = false) {
    this.message = text ? { text, bad, at: Date.now() } : null;
    this.draw();
  }

  request() {
    const requested = requestFields(this.key, this.difficulty);
    if (requested.error !== undefined) return this.say(requested.error, true);
    this.sending = true;
    this.act("request", requested.fields).then(
      () => {
        this.sending = false;
        this.key = "";
        this.say(REQUESTED);
      },
      () => (this.sending = false),
    );
  }

  keydown(event: KeyboardEvent) {
    event.stopPropagation();
    if (event.key === "Enter") {
      event.preventDefault();
      this.request();
    }
  }

  toggleHistory() {
    this.historyOpen = !this.historyOpen;
    this.draw();
  }

  toggleOpen() {
    const toggle = this.view && this.view.toggle;
    if (toggle)
      this.act(toggle.command.action, toggle.command.fields).catch(() => {});
  }

  clear() {
    this.act("queueClear").catch(() => {});
  }

  // the viewer's latest request (!oops)
  oops() {
    this.act("chat", { text: "!oops" }).catch(() => {});
  }

  // A request's moderator menu.
  menu(view: QueueItemView, anchor: Element) {
    const queue = this.panel.model.queue;
    const item = view.playing
      ? queue && queue.current
      : queue && queue.items.find((queued) => queued.id === view.id);
    if (!item) return;
    const menu = this.panel.model.queueMenu(item, view.playing);
    const items = menu.items.map((entry) => ({
      label: entry.label,
      warn: entry.warn,
      run: () => {
        if (entry.action === "note") this.note(item);
        else if (entry.command)
          this.act(entry.command.action, entry.command.fields).then(
            () => entry.done && this.say(entry.done),
            () => {},
          );
      },
    }));
    this.panel.openMenu({ head: menu.head, items }, anchor);
  }

  note(item: Json) {
    const prompt = notePrompt(item);
    const text = window.prompt(prompt.question, prompt.value);
    if (text === null) return;
    const command = noteCommand(item, text);
    this.act(command.action, command.fields).catch(() => {});
  }
}
