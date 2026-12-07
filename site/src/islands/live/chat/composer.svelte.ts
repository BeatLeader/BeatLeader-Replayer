// The chat's composer: its text and reply, the `!` command / `@` people dropdown for the caret, the emote picker.
import { flushSync } from "svelte";
import {
  chatterItem,
  commandItem,
  countText,
  dropAt,
  dropInsert,
  emoteInsert,
  errorLine,
  insertAt,
  mentionInsert,
  sendFields,
  shownError,
  type ChatMessage,
  type ChatterItemView,
  type CommandError,
  type CommandItemView,
  type ComposeContext,
  type ComposerView,
  type Emote,
  type EmotePickerView,
  type Json,
  type MessageRow,
  type ShownError,
} from "../../../app/live/shell/index.ts";
import type { ChatPanel } from "./chat-panel.svelte.ts";

const BLUR_CLOSE_MS = 150;

type DropItem =
  { kind: "command"; command: Json } | { kind: "mention"; chatter: Json };

type DropItemView =
  | { command: CommandItemView; chatter?: undefined }
  | { chatter: ChatterItemView; command?: undefined };

export class ChatComposer {
  text = $state("");
  pickerOpen = $state(false);
  view = $state.raw<ComposerView | null>(null);
  errorLine = $state<string | null>(null);
  picker = $state.raw<EmotePickerView | null>(null);
  dropView = $state.raw<{ items: DropItemView[]; at: number } | null>(null);
  count = $derived(countText(this.text));
  input = $state.raw<HTMLInputElement | null>(null);
  pickerEl = $state.raw<HTMLElement | null>(null);
  emoteButton = $state.raw<HTMLElement | null>(null);
  replyTo: ChatMessage | null = null;
  error: ShownError | null = null;
  readonly #panel: ChatPanel;
  #sending = false;
  // the `@` dropdown's picks (ids for chat.mentions)
  #picked: { id: Json; name: string }[] = [];
  #drop: { context: ComposeContext; items: DropItem[]; at: number } | null =
    null;
  #dropTimer: ReturnType<typeof setTimeout> | undefined;
  #dropToken = 0;

  constructor(panel: ChatPanel) {
    this.#panel = panel;
  }

  send() {
    const fields = sendFields(
      this.input ? this.input.value : this.text,
      this.replyTo ? this.replyTo.id : null,
      this.#picked,
    );
    if (!fields) return;
    this.#sending = true;
    this.closeDrop();
    this.#panel.socket.command("chat", fields).then(
      () => {
        this.#sending = false;
        this.text = "";
        this.replyTo = null;
        this.#picked = [];
        this.setError(null);
        this.#panel.draw();
      },
      (error: CommandError) => {
        this.#sending = false;
        this.setError(error);
      },
    );
  }

  setError(error: CommandError | null) {
    this.error = error ? shownError(error, this.#panel.live.name) : null;
    this.draw();
  }

  draw() {
    const name = this.#panel.live.name;
    this.view = this.#panel.model.composer(
      name,
      this.#sending,
      this.replyTo,
      Date.now(),
    );
    // a refusal with a wait goes when the wait is over; one without, after a few seconds
    const line = this.error && errorLine(this.error, name);
    if (!line) this.error = null;
    this.errorLine = line || null;
    this.drawPicker();
  }

  reply(row: MessageRow) {
    this.replyTo = this.#panel.messageOf(row.id);
    this.draw();
    if (this.input) this.input.focus();
  }

  // the name as it is (PROTOCOL 2.8: names may hold spaces), its id picked for the server's match
  mention(user: Json) {
    this.text = mentionInsert(this.text, user);
    this.#picked.push({ id: user.id, name: String(user.name) });
    if (this.input) this.input.focus();
  }

  cancelReply() {
    this.replyTo = null;
    this.draw();
  }

  keydown(event: KeyboardEvent) {
    // the page's hotkeys stay off while typing
    event.stopPropagation();
    const drop = this.#drop;
    if (drop && drop.items.length) {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const count = drop.items.length;
        drop.at =
          (drop.at + (event.key === "ArrowDown" ? 1 : count - 1)) % count;
        this.#drawDrop();
        return;
      }
      if (event.key === "Enter" || event.key === "Tab") {
        event.preventDefault();
        this.pickDrop(drop.at);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        this.closeDrop();
        return;
      }
    }
    if (event.key === "Enter") {
      event.preventDefault();
      this.send();
    } else if (event.key === "Escape") {
      this.replyTo = null;
      this.pickerOpen = false;
      this.draw();
    }
  }

  blurred() {
    setTimeout(
      () => document.activeElement !== this.input && this.closeDrop(),
      BLUR_CLOSE_MS,
    );
  }

  updateDrop() {
    const input = this.input;
    if (!input) return;
    const value = input.value;
    const { context, ask } = this.#panel.model.dropAsk(
      value,
      input.selectionEnd === null ? value.length : input.selectionEnd,
    );
    if (ask.kind === "close" || !context) return this.closeDrop();
    if (ask.kind === "commands") {
      this.#drop = {
        context,
        items: ask.matches.map((command) => ({ kind: "command", command })),
        at: 0,
      };
      return this.#drawDrop();
    }
    // the server's chatters (PROTOCOL 2.8); the last answer stays while the next is asked for
    const token = ++this.#dropToken;
    if (!this.#drop || this.#drop.context.kind !== "mention")
      this.#drop = { context, items: [], at: 0 };
    this.#drop.context = context;
    clearTimeout(this.#dropTimer);
    this.#dropTimer = setTimeout(() => {
      this.#panel.socket.command("chatters", ask.fields).then(
        (answer) => {
          const drop = this.#drop;
          if (
            token !== this.#dropToken ||
            !drop ||
            drop.context.kind !== "mention"
          )
            return;
          const chatters = this.#panel.model.chatters(answer);
          drop.items = chatters.map((chatter) => ({
            kind: "mention",
            chatter,
          }));
          drop.at = dropAt(drop.at, chatters.length);
          this.#drawDrop();
        },
        () => {},
      );
    }, ask.delayMs);
    this.#drawDrop();
  }

  #drawDrop() {
    const drop = this.#drop;
    this.dropView =
      drop && drop.items.length
        ? {
            at: drop.at,
            items: drop.items.map((item): DropItemView =>
              item.kind === "command"
                ? { command: commandItem(item.command) }
                : { chatter: chatterItem(item.chatter) },
            ),
          }
        : null;
  }

  pickDrop(index: number) {
    const drop = this.#drop;
    const item = drop && drop.items[index];
    if (!drop || !item || !this.input) return;
    const command = item.kind === "command";
    if (item.kind === "mention")
      this.#picked.push({
        id: item.chatter.id,
        name: String(item.chatter.name),
      });
    const inserted = insertAt(
      this.input.value,
      drop.context.start,
      drop.context.end,
      dropInsert(
        item.kind === "command" ? item.command : item.chatter,
        command,
      ),
    );
    this.#setText(inserted.text, inserted.caret);
    this.closeDrop();
  }

  closeDrop() {
    clearTimeout(this.#dropTimer);
    this.#dropToken++;
    this.#drop = null;
    this.dropView = null;
  }

  // the live view left
  stop() {
    clearTimeout(this.#dropTimer);
  }

  // The text with the caret at `caret`, focused.
  #setText(text: string, caret: number) {
    this.text = text;
    flushSync();
    if (!this.input) return;
    this.input.focus();
    this.input.setSelectionRange(caret, caret);
  }

  // The channel's emotes, then the global ones (a channel emote of the same code hides the global one: PROTOCOL 2.7).
  drawPicker() {
    this.picker = this.#panel.model.emotePicker(this.#panel.live.name);
  }

  toggleEmotes(event: Event) {
    event.stopPropagation();
    this.pickerOpen = !this.pickerOpen;
    this.drawPicker();
  }

  pickEmote(emote: Emote) {
    const input = this.input;
    if (!input) return;
    const inserted = emoteInsert(
      input.value,
      input.selectionEnd === null ? input.value.length : input.selectionEnd,
      emote.code,
    );
    this.#setText(inserted.text, inserted.caret);
  }
}
