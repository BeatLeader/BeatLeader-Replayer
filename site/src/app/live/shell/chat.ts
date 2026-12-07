import { json, optional, parse, wasm } from "./package.ts";
import type {
  Json,
  ComposeContext,
  Emote,
  Part,
  LinkPart,
  ChatMessage,
  You,
  ChannelInfo,
  Queue,
  QueueItem,
  PanelHead,
  Tab,
  PanelTabs,
  PinnedView,
  MessageList,
  PollView,
  ComposerView,
  Menu,
  DropAsk,
  EmotePickerView,
  AboutView,
  ModDrawerView,
  Command,
  QueueView,
  ToolsView,
} from "./types.ts";

export const CHAT = parse(wasm.chat_tables());
export const MAX_TEXT: number = CHAT.MAX_TEXT;

export const youRank = (you: Json): number => wasm.you_rank(json(you));
export const canModerate = (you: Json): boolean => wasm.can_moderate(json(you));
export const canSetRoles = (you: Json): boolean =>
  wasm.can_set_roles(json(you));
export const outranks = (you: Json, target: Json): boolean =>
  wasm.outranks(json(you), json(target));

export function commandMatches(
  commands: Json[] | null | undefined,
  you: Json,
  prefix?: unknown,
): Json[] {
  const list = commands || [];
  return parse(
    wasm.command_matches(
      json(list),
      json(you),
      prefix ? String(prefix) : undefined,
    ),
  ).map(([k, alias]: [number, string | null]) => ({ ...list[k], alias }));
}

export const composeContext = (
  text: string,
  caret = text.length,
): ComposeContext | null =>
  parse(wasm.compose_context(String(text || ""), caret));
export const insertAt = (
  text: string,
  start: number,
  end: number,
  insert: unknown,
): { text: string; caret: number } =>
  parse(wasm.insert_at(text, start, end, String(insert)));

const optionalJson = (text: string | undefined) =>
  text === undefined ? undefined : parse(text);

/** A channel emote wins over a global one of the same code (PROTOCOL 2.7). */
export class EmoteIndex {
  core: InstanceType<typeof wasm.LiveEmoteIndex>;
  byCode: { get(code: string): Emote | undefined };
  byId: { get(id: Json): Emote | undefined };
  constructor(core: InstanceType<typeof wasm.LiveEmoteIndex>) {
    this.core = core;
    this.byCode = { get: (code) => optionalJson(core.by_code(String(code))) };
    this.byId = { get: (id) => optionalJson(core.by_id(json(id))) };
  }
}
export const emoteIndex = (info: Json) =>
  new EmoteIndex(
    new wasm.LiveEmoteIndex(
      json({
        emotes: (info && info.emotes) || [],
        globalEmotes: (info && info.globalEmotes) || [],
      }),
    ),
  );

export function messageParts(
  m: Json,
  {
    youId = null,
    youName = null,
    emotes = null,
  }: { youId?: Json; youName?: Json; emotes?: EmoteIndex | null } = {},
): Part[] {
  const args = [
    json(m),
    optional(youId || undefined),
    optional(youName || undefined),
  ] as const;
  return parse(
    emotes ? emotes.core.message_parts(...args) : wasm.message_parts(...args),
  );
}
export const mentionsYou = (m: Json, you: Json): boolean =>
  wasm.mentions_you(json(m), json(you));
export const repliesToYou = (m: Json, you: Json): boolean =>
  wasm.replies_to_you(json(m), json(you));
export const linkParts = (text: string): LinkPart[] =>
  parse(wasm.link_parts(String(text)));
export const difficultyLabel = (d: unknown): string =>
  wasm.difficulty_label(d ? String(d) : undefined);
/** m:ss (h:mm:ss from an hour). */
export const lengthText = (s: unknown): string => wasm.length_text(json(s));
/** PROTOCOL 2.6: a BeatSaver key or link. */
export const requestKey = (input: unknown): string | null =>
  wasm.request_key(String(input || "")) ?? null;
export const quizPhase = (
  p: Json,
): "poll" | "voting" | "closed" | "revealed" | "cancelled" =>
  wasm.quiz_phase(json(p)) as
    "poll" | "voting" | "closed" | "revealed" | "cancelled";
export const textParts = (
  text: string,
  me?: unknown,
): ({ text: string } | { mention: string; me: boolean })[] =>
  parse(wasm.text_parts(String(text), me ? String(me) : undefined));
export const mentions = (text: string, me?: unknown): boolean =>
  wasm.mentions(String(text), me ? String(me) : undefined);
export const errorText = (e: Json, name = "the streamer"): string =>
  wasm.error_text(json(e), String(name));
export const cantChatText = (
  you: Json,
  name = "the streamer",
  now = Date.now(),
): string | null => wasm.cant_chat_text(json(you), String(name), now) ?? null;

interface ChatSnapshot {
  messages: ChatMessage[];
  settings: Json;
  pinned: ChatMessage | null;
  poll: Json;
  you: You | null;
  hasMore: boolean;
  lastSeq: number;
  features: string[];
  info: ChannelInfo | null;
  infoVersion: number | null;
  queue: Queue | null;
  quizResults: Map<Json, Json>;
  leaderboard: Json;
}

export class ChatModel {
  core = new wasm.LiveChat();
  cached: ChatSnapshot | null = null;
  cachedVersion = -1;
  index: EmoteIndex | null = null;
  indexVersion = -1;

  get snap(): ChatSnapshot {
    const v = this.core.revision;
    if (v !== this.cachedVersion || !this.cached) {
      const s = parse(this.core.snapshot());
      s.quizResults = new Map(s.quizResults);
      this.cached = s;
      this.cachedVersion = v;
    }
    return this.cached!;
  }
  get messages(): ChatMessage[] {
    return this.snap.messages;
  }
  get settings(): Json {
    return this.snap.settings;
  }
  get pinned(): ChatMessage | null {
    return this.snap.pinned;
  }
  get poll(): Json {
    return this.snap.poll;
  }
  get you(): You | null {
    return this.snap.you;
  }
  get hasMore(): boolean {
    return this.snap.hasMore;
  }
  get lastSeq(): number {
    return this.snap.lastSeq;
  }
  get version(): number {
    return this.core.version;
  }
  get features(): string[] {
    return this.snap.features;
  }
  get info(): ChannelInfo | null {
    return this.snap.info;
  }
  get infoVersion(): number | null {
    return this.snap.infoVersion;
  }
  get queue(): Queue | null {
    return this.snap.queue;
  }
  get quizResults(): Map<Json, Json> {
    return this.snap.quizResults;
  }
  get leaderboard(): Json {
    return this.snap.leaderboard;
  }
  get emotes(): EmoteIndex {
    if (this.indexVersion !== this.core.revision || !this.index) {
      this.index = new EmoteIndex(this.core.emote_index());
      this.indexVersion = this.core.revision;
    }
    return this.index;
  }

  reset() {
    this.core.reset();
  }
  state(msg: Json, fresh = false): boolean {
    return this.core.state(json(msg), !!fresh);
  }
  has(name: string): boolean {
    return this.core.has(name);
  }
  setInfo(info: Json) {
    this.core.set_info(json(info));
  }
  setQueue(q: Json) {
    this.core.set_queue(json(q));
  }
  quizResult(r: Json) {
    this.core.quiz_result(json(r));
  }
  setLeaderboard(lb: Json) {
    this.core.set_leaderboard(json(lb));
  }
  myRequests(): QueueItem[] {
    const items = this.queue ? this.queue.items : [];
    return Array.from(this.core.my_requests() as Uint32Array, (k) => items[k]);
  }
  historyRequest(): { afterSeq?: number; limit: number } {
    return parse(this.core.history_request());
  }
  history(msg: Json) {
    this.core.history(json(msg));
  }
  add(message: Json): boolean {
    return this.core.add(json(message));
  }
  deleted(messageId: Json): number {
    return this.core.deleted(json(messageId));
  }
  userCleared(userId: Json): number {
    return this.core.user_cleared(json(userId));
  }
  cleared(): number {
    return this.core.cleared();
  }
  setPinned(message: Json) {
    this.core.set_pinned(json(message));
  }
  setSettings(s: Json) {
    this.core.set_settings(json(s));
  }
  setYou(you: Json) {
    this.core.set_you(json(you));
  }
  setPoll(p: Json) {
    this.core.set_poll(json(p));
  }
  voted(pollId: Json, option: Json) {
    this.core.voted(json(pollId), json(option));
  }
  visible({
    live = true,
    recordingId = null,
    t: time = 0,
  }: { live?: boolean; recordingId?: Json; t?: number } = {}): {
    list: ChatMessage[];
    later: number;
  } {
    const r = parse(
      this.core.visible(live ? "null" : json({ recordingId, t: time })),
    );
    const all = this.messages;
    return {
      list: live ? all : r.list.map((k: number) => all[k]),
      later: r.later,
    };
  }
  marks(recordingId: Json): number[] {
    return Array.from(this.core.marks(json(recordingId)) as Float64Array);
  }

  panelHead(
    name: string,
    channel: Json,
    profile: Json,
    back?: number,
  ): PanelHead {
    return parse(
      this.core.panel_head(String(name), json(channel), json(profile), back),
    );
  }
  panelTabs(queueRefused: boolean, tab: Tab): PanelTabs {
    return parse(this.core.panel_tabs(!!queueRefused, tab));
  }
  chatModes(): string[] {
    return parse(this.core.chat_modes());
  }
  pinnedView(): PinnedView | null {
    return parse(this.core.pinned_view());
  }
  messageList(
    back: { recordingId: Json; t: number } | null,
    unread: number,
  ): MessageList {
    return parse(this.core.message_list(json(back), unread));
  }
  pollView(
    state: {
      pollCollapsed: boolean;
      showBoard: boolean;
      boardRefused: boolean;
    },
    serverNow: number,
  ): PollView | null {
    return parse(this.core.poll_view(json(state), serverNow));
  }
  revealOptions(): [Json, string][] {
    return parse(this.core.reveal_options());
  }
  composer(
    name: string,
    sending: boolean,
    replyTo: ChatMessage | null,
    now = Date.now(),
  ): ComposerView {
    return parse(
      this.core.composer(String(name), !!sending, json(replyTo), now),
    );
  }
  userMenu(user: Json): Menu {
    return parse(this.core.user_menu(json(user)));
  }
  dropAsk(
    value: string,
    caret: number,
  ): { context: ComposeContext | null; ask: DropAsk } {
    const r = parse(this.core.drop_ask(value, caret));
    if (r.ask.kind === "commands") {
      const list = (this.info && this.info.commands) || [];
      r.ask.matches = r.ask.matches.map(
        ([k, alias]: [number, string | null]) => ({ ...list[k], alias }),
      );
    }
    return r;
  }
  chatters(reply: Json): Json[] {
    return parse(this.core.chatters(json(reply)));
  }
  emotePicker(name: string): EmotePickerView | null {
    return parse(this.core.emote_picker(String(name)));
  }
  aboutView(): AboutView {
    return parse(this.core.about_view());
  }
  modDrawer(modList: Json, modLog: Json[], serverNow: number): ModDrawerView {
    return parse(this.core.mod_drawer(json(modList), json(modLog), serverNow));
  }
  ticks(errorShown: boolean): boolean {
    return this.core.ticks(!!errorShown);
  }
  voteCommand(option: Json): Command | null {
    return parse(this.core.vote_command(json(option)));
  }
  queueView(
    historyOpen: boolean,
    note: { text: string; bad: boolean; at: number } | null,
    now = Date.now(),
  ): QueueView {
    return parse(this.core.queue_view(!!historyOpen, json(note), now));
  }
  queueMenu(item: Json, playing: boolean): Menu {
    return parse(this.core.queue_menu(json(item), !!playing));
  }
  toolsView(
    note: { text: string; at: number } | null,
    now: number,
    name: string,
    busy: boolean,
  ): ToolsView | null {
    return parse(this.core.tools_view(json(note), now, String(name), !!busy));
  }
}
