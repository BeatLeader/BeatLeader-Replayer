// The live view's chat panel: docked right on desktop, a sheet above the bar on phones; watching back, the messages
// up to the song time. The model and every view are crates/bsr-shell-live's.
import { flushSync } from "svelte";
import {
  ChatModel,
  canModerate,
  countsUnread,
  markLefts,
  panelHidden,
  refreshesModList,
  timeoutMenu,
  unreadBadge,
  type AboutView,
  type Channel,
  type ChatMessage,
  type CommandError,
  type Json,
  type LiveSocket,
  type Menu,
  type MessageList,
  type MessageRow,
  type PanelHead,
  type PanelTabs,
  type PinnedView,
  type Tab,
} from "../../../app/live/shell/index.ts";
import { mountChat, mountChatMarks } from "../mount.ts";
import { ChatPoll } from "./chat-poll.svelte.ts";
import { ChatComposer } from "./composer.svelte.ts";
import { ChatTools } from "./moderation/chat-tools.svelte.ts";
import { ChatModeration } from "./moderation/moderation.svelte.ts";
import { QueueTab } from "./queue/queue-tab.svelte.ts";

const TICK_MS = 1000;
// the list is at its bottom within this many px
const BOTTOM_SLACK = 24;
const MENU_WIDTH = 200;
const MENU_MARGIN = 8;
// the room kept under a menu for its items
const MENU_HEIGHT = 280;
const HIDDEN_KEY = "liveChatHidden";

// What the panel reads of the live view (src/app/live/live.ts).
interface ChatHost {
  socket: LiveSocket | null;
  readonly name: string;
  channel: Channel | null;
  profile: { avatar?: string } | null;
  following: boolean;
  url: string;
  playerId: string;
  page: {
    load(): { live?: { kind: string; recordingId?: Json } } | null;
    currentTime(): number;
    duration?(): number;
  };
  goLive(): void;
}

type PageLoad = ReturnType<ChatHost["page"]["load"]>;

interface MenuEntry {
  label: string;
  warn: boolean;
  run(): void;
}

interface MenuView {
  head: string;
  items: MenuEntry[];
  left: number;
  top: number;
}

function restore(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function save(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {}
}

export class ChatPanel {
  live: ChatHost;
  socket: LiveSocket;
  model = new ChatModel();
  queue: QueueTab;
  tools: ChatTools;
  composer: ChatComposer;
  poll: ChatPoll;
  moderation: ChatModeration;
  hidden = $state(false);
  tab = $state<Tab>("chat");
  unread = $state(0);
  head = $state.raw<PanelHead | null>(null);
  // the head's avatar once known
  avatar = $state("");
  tabs = $state.raw<PanelTabs | null>(null);
  modes = $state.raw<string[]>([]);
  pinned = $state.raw<PinnedView | null>(null);
  list = $state.raw<MessageList | null>(null);
  about = $state.raw<AboutView | null>(null);
  menu = $state.raw<MenuView | null>(null);
  marks = $state.raw<number[]>([]);
  badge = $derived(unreadBadge(this.hidden, this.unread));
  listEl = $state.raw<HTMLElement | null>(null);
  menuEl = $state.raw<HTMLElement | null>(null);
  // a server that refuses getQueue (e.g. to a guest): no Queue tab
  queueRefused = false;
  #atBottom = true;
  #drawnKey = "";
  #marksKey: string | null = null;
  // the click that opened the menu (it reaches the document after)
  #menuOpener: Event | null = null;
  #timer: ReturnType<typeof setInterval>;
  #removeUi: (() => void) | null = null;
  #removeMarks: (() => void) | null = null;

  // `stream`: ?stream=1 (no panel drawn); `phone`: a narrow page (the chat starts closed, the poll card collapsed)
  constructor(
    live: ChatHost,
    {
      stream = false,
      phone = false,
    }: { stream?: boolean; phone?: boolean } = {},
  ) {
    this.live = live;
    this.socket = live.socket!;
    this.queue = new QueueTab(this);
    this.tools = new ChatTools(this);
    this.composer = new ChatComposer(this);
    this.poll = new ChatPoll(this, phone);
    this.moderation = new ChatModeration(this);
    // the viewer's own choice once made, else open on desktop, closed on phones
    this.hidden = panelHidden(stream, restore(HIDDEN_KEY), phone);
    const socket = this.socket;
    socket.on("state", (message, how) => this.onState(message, how));
    socket.on("chat", (message) => this.onChat(message.message));
    socket.on(
      "messageDeleted",
      (message) => this.model.deleted(message.messageId) && this.draw(),
    );
    socket.on(
      "userCleared",
      (message) => this.model.userCleared(message.userId) && this.draw(),
    );
    socket.on("chatCleared", () => (this.model.cleared(), this.draw()));
    socket.on(
      "pinned",
      (message) => (this.model.setPinned(message.message), this.draw()),
    );
    socket.on(
      "poll",
      (message) => (this.model.setPoll(message.poll), this.draw()),
    );
    socket.on(
      "pollVote",
      (message) => (
        this.model.voted(message.pollId, message.option),
        this.draw()
      ),
    );
    socket.on(
      "settings",
      (message) => (this.model.setSettings(message.settings), this.draw()),
    );
    socket.on(
      "you",
      (message) => (this.model.setYou(message.you), this.draw()),
    );
    socket.on("channelInfo", (message) => {
      // a reply comes through its command's promise
      if (message.requestId) return;
      this.model.setInfo(message);
      this.draw(true);
      if (this.moderation.open) this.moderation.draw();
    });
    socket.on("queue", (message) => {
      if (message.requestId) return;
      this.model.setQueue(message);
      this.draw(true);
    });
    socket.on(
      "quizResult",
      (message) => (this.model.quizResult(message), this.draw(true)),
    );
    socket.on("modLog", (message) => this.moderation.logged(message.entry));
    this.#timer = setInterval(() => this.#tick(), TICK_MS);
    if (!stream) {
      this.#removeUi = mountChat(this);
      this.draw(true);
    }
  }

  onState(message: Json, how: { fresh?: boolean } = {}) {
    const fetchInfo = this.model.state(message, !!how.fresh);
    this.socket.command("chatHistory", this.model.historyRequest()).then(
      (history) => (this.model.history(history), this.draw()),
      () => {},
    );
    if (fetchInfo) this.#loadInfo();
    if (this.model.has("requests")) this.#loadQueue();
    if (canModerate(this.model.you)) this.moderation.loadList();
    this.draw();
  }

  #loadInfo() {
    this.socket.command("channelInfo").then(
      (answer) => {
        this.model.setInfo(answer);
        this.draw(true);
        if (this.moderation.open) this.moderation.draw();
      },
      () => {},
    );
  }

  // a server that refuses it (e.g. to a guest): no Queue tab, no error
  #loadQueue() {
    this.socket.command("getQueue").then(
      (answer) => {
        this.queueRefused = false;
        this.model.setQueue(answer);
        this.draw(true);
      },
      (error: CommandError) => {
        if (error && error.code === "closed") return;
        this.queueRefused = true;
        this.draw(true);
      },
    );
  }

  onChat(message: Json) {
    if (!this.model.add(message)) return;
    if (countsUnread(this.hidden, this.#atBottom, this.tab)) this.unread++;
    this.draw();
  }

  mod(action: string, fields: Record<string, Json> = {}): Promise<Json> {
    return this.socket.command(action, fields).then(
      (answer) => {
        if (refreshesModList(action)) this.moderation.loadList();
        if (this.composer.error) this.composer.setError(null);
        return answer;
      },
      (error: CommandError) => {
        this.composer.setError(error);
        throw error;
      },
    );
  }

  // the live view left: the panel, its bar button, its marks and its timers gone
  destroy() {
    clearInterval(this.#timer);
    this.composer.stop();
    if (this.#removeUi) this.#removeUi();
    if (this.#removeMarks) this.#removeMarks();
    this.#removeUi = this.#removeMarks = null;
  }

  setHidden(on: boolean) {
    this.hidden = !!on;
    if (this.hidden) this.moderation.shown = false;
    else {
      this.unread = 0;
      this.#scrollDown();
    }
    save(HIDDEN_KEY, this.hidden ? "1" : "0");
  }

  #scrollDown() {
    flushSync();
    if (this.listEl) this.listEl.scrollTop = this.listEl.scrollHeight;
    this.#atBottom = true;
  }

  listScrolled() {
    const list = this.listEl!;
    this.#atBottom =
      list.scrollHeight - list.scrollTop - list.clientHeight < BOTTOM_SLACK;
    if (this.#atBottom && this.unread) this.unread = 0;
  }

  newBarClicked() {
    if (this.live.following) this.#scrollDown();
    else this.live.goLive();
  }

  // countdowns: the poll's time left, a timeout, an error's retry
  #tick() {
    if (this.model.ticks(!!this.composer.error)) this.draw(true);
  }

  // live.ts calls it every 250 ms: it redraws only when the model or the view's time changed (or `force`).
  draw(force = false) {
    if (!this.#removeUi) return;
    const model = this.model;
    const live = this.live;
    const load = live.page.load();
    const back =
      load && load.live && load.live.kind === "map" && !live.following
        ? { recordingId: load.live.recordingId, t: live.page.currentTime() }
        : null;
    const key = `${model.version}|${back ? back.recordingId + ":" + Math.floor(back.t) : "live"}|${this.hidden}|${this.tab}`;
    if (!force && key === this.#drawnKey) return;
    this.#drawnKey = key;
    this.head = model.panelHead(
      live.name,
      live.channel,
      live.profile,
      back ? back.t : undefined,
    );
    if (this.head.avatar) this.avatar = this.head.avatar;
    this.tabs = model.panelTabs(this.queueRefused, this.tab);
    this.tab = this.tabs.tab;
    if (this.tab === "queue") this.queue.draw();
    if (this.tab === "about") this.drawAbout();
    this.modes = model.chatModes();
    this.pinned = model.pinnedView();
    this.poll.draw();
    this.#drawList(back);
    this.composer.draw();
    this.#drawMarks(load);
  }

  // The timeline's chat marks of the recording that plays.
  #drawMarks(load: PageLoad) {
    const page = this.live.page;
    const duration = page.duration ? page.duration() : 0;
    const recordingId =
      load && load.live && load.live.kind === "map"
        ? load.live.recordingId
        : null;
    const marks =
      recordingId !== null && recordingId !== undefined && duration > 0
        ? markLefts(this.model.marks(recordingId), duration)
        : [];
    const key = `${recordingId}|${marks.length}|${Math.round(duration)}`;
    if (key === this.#marksKey) return;
    if (!this.#removeMarks) this.#removeMarks = mountChatMarks(this);
    if (!this.#removeMarks) return;
    this.#marksKey = key;
    this.marks = marks;
  }

  #drawList(back: { recordingId: Json; t: number } | null) {
    const stick = this.#atBottom;
    this.list = this.model.messageList(back, this.unread);
    if (stick) this.#scrollDown();
  }

  messageOf(id: Json): ChatMessage | null {
    return this.model.messages.find((message) => message.id === id) || null;
  }

  timeoutMenu(row: MessageRow, anchor: Element) {
    this.openMenu(this.#entries(timeoutMenu(row.user || {}), row), anchor);
  }

  userMenu(row: MessageRow, anchor: Element, opener: Event) {
    this.openMenu(
      this.#entries(this.model.userMenu(row.user || {}), row),
      anchor,
      opener,
    );
  }

  // A name's menu and a message's: what each entry does.
  #entries(menu: Menu, row: MessageRow): { head: string; items: MenuEntry[] } {
    const user = row.user || {};
    const items = menu.items.map((item) => ({
      label: item.label,
      warn: item.warn,
      run: () => {
        if (item.action === "mention") this.composer.mention(user);
        else if (item.action === "reply") this.composer.reply(row);
        else if (item.action === "profile")
          window.open(item.url, "_blank", "noopener");
        else if (item.command)
          this.mod(item.command.action, item.command.fields);
      },
    }));
    return { head: menu.head, items };
  }

  // `opener`: the click that opens it, which the document's click then ignores.
  openMenu(
    menu: { head: string; items: MenuEntry[] },
    anchor: Element,
    opener: Event | null = null,
  ) {
    const rect = anchor.getBoundingClientRect();
    this.#menuOpener = opener;
    this.menu = {
      ...menu,
      left: Math.max(
        MENU_MARGIN,
        Math.min(window.innerWidth - MENU_WIDTH - MENU_MARGIN, rect.left),
      ),
      top: Math.max(
        MENU_MARGIN,
        Math.min(window.innerHeight - MENU_HEIGHT, rect.bottom + 4),
      ),
    };
  }

  pick(entry: MenuEntry) {
    this.menu = null;
    entry.run();
  }

  documentClick(event: MouseEvent) {
    const target = event.target as Node | null;
    const inside = (el: HTMLElement | null) =>
      !!el && !!target && el.contains(target);
    const composer = this.composer;
    if (
      composer.pickerOpen &&
      !inside(composer.pickerEl) &&
      target !== composer.emoteButton
    )
      composer.pickerOpen = false;
    if (this.menu && event !== this.#menuOpener && !inside(this.menuEl))
      this.menu = null;
  }

  hotkey(event: KeyboardEvent) {
    const target = event.target as Element | null;
    if (
      event.code === "KeyC" &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !(target && /INPUT|TEXTAREA/.test(target.tagName))
    )
      this.setHidden(!this.hidden);
  }

  showTab(tab: Tab) {
    this.tab = tab;
    if (tab === "queue" && !this.model.queue && this.model.has("requests"))
      this.#loadQueue();
    if (tab === "chat") this.unread = 0;
    this.draw(true);
    if (tab === "chat") this.#scrollDown();
  }

  // PROTOCOL 2.9: plain text, its URLs linked.
  drawAbout() {
    this.about = this.model.aboutView();
  }

  editAbout() {
    this.tools.editingAbout = true;
    this.drawAbout();
  }
}
