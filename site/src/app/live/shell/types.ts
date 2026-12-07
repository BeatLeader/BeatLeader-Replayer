// The server's shapes (BeatLeader-Replay-Sockets PROTOCOL.md) and the package's views.

// the server's JSON where the page passes it through

export type Json = any;

export interface ReplayInfo {
  version: string;
  gameVersion: string;
  timestamp: string;
  playerID: string;
  playerName: string;
  platform: string;
  trackingSystem: string;
  hmd: string;
  controller: string;
  hash: string;
  songName: string;
  mapper: string;
  difficulty: string;
  score: number;
  mode: string;
  environment: string;
  modifiers: string;
  jumpDistance: number;
  leftHanded: boolean;
  height: number;
  startTime: number;
  failTime: number;
  speed: number;
}

export interface RecordingSummary {
  id: Json;
  finished?: boolean;
  endType?: string;
  info?: Partial<ReplayInfo>;
  [key: string]: Json;
}

export interface UpNextAnnouncement {
  hash?: string;
  mode?: string;
  difficulty?: string | null;
  startsAt?: number;
  [key: string]: Json;
}

export interface Channel {
  activity?: "map" | "menu" | "offline";
  status?: string;
  online?: boolean;
  recording?: RecordingSummary | null;
  map?: Json;
  viewers?: Json;
  upNext?: UpNextAnnouncement | null;
  avatar?: string;
  name?: string;
  [key: string]: Json;
}

export interface You {
  id?: string;
  name?: string;
  role?: string;
  admin?: boolean;
  canChat?: boolean;
  [key: string]: Json;
}

export interface ChatUser {
  id: string;
  name: string;
  role?: string;
  [key: string]: Json;
}

export interface ChatMessage {
  id: Json;
  text?: string;
  user?: ChatUser;
  [key: string]: Json;
}

export interface Emote {
  id: string;
  code: string;
  url: string;
}

export interface QueueItem {
  id: Json;
  key?: string;
  [key: string]: Json;
}

export interface Queue {
  current: QueueItem | null;
  items: QueueItem[];
  [key: string]: Json;
}

export interface ChannelInfo {
  about: { description?: string; links?: { title: string; url: string }[] };
  commands: Json[];
  emotes: Emote[];
  globalEmotes: Emote[];
  requests: Json;
}

export interface CommandError {
  code?: string;
  error?: string;
  retryAfter?: number;
  [key: string]: Json;
}

export interface Section {
  type: number;
  start: number;
  body: number;
  end: number;
  info?: ReplayInfo;
  infoEnd?: number;
  endType?: number;
  failTime?: number;
  shouldUpload?: boolean;
  count?: number;
  records?: number;
  firstTime?: number;
  lastTime?: number;
}

export type PlayerCall =
  | { kind: "info"; bytes: Uint8Array; info: ReplayInfo }
  | { kind: "frames"; bytes: Uint8Array; count: number; lastTime: number }
  | { kind: "events"; type: number; bytes: Uint8Array; count: number }
  | {
      kind: "end";
      bytes: Uint8Array;
      info: ReplayInfo;
      endType: number;
      failTime: number;
      shouldUpload: boolean;
    };

export interface Taken {
  generation: number;
  id: Json;
  from: number;
  bytes: Uint8Array;
}

export interface Command {
  action: string;
  fields: Record<string, Json>;
}

export interface MenuItem {
  label: string;
  warn: boolean;
  action: "mention" | "reply" | "profile" | "command" | "note";
  url?: string;
  command?: Command;
  done?: string | null;
}

export interface Menu {
  head: string;
  items: MenuItem[];
}

export type Piece =
  | { text: string }
  | { link: string }
  | { mention: string; me: boolean }
  | { emote: Emote }
  | { command: string };
export type Part =
  | { text: string }
  | { mention: { userId: string | null; name: string }; me: boolean }
  | { emote: Emote };
export type LinkPart = { text: string } | { link: string };
export type Badge = { class: "caster" | "mod" | "vip"; label: string } | null;

export interface MessageRow {
  id: Json;
  mine: boolean;
  replyToYou: boolean;
  mention: boolean;
  bot: boolean;
  reply: { toYou: boolean; text: string } | null;
  mentionTag: boolean;
  time: string | null;
  badge: Badge;
  supporter: boolean;
  name: string;
  nameClass: string;
  pieces: Piece[];
  actions: { reply: boolean; pin: boolean; delete: boolean; punish: boolean };
  user: Json;
}

export interface MessageList {
  rows: MessageRow[];
  empty: string;
  newBar: string | null;
}

export interface PanelHead {
  name: string;
  avatar: string;
  sub: string;
  moderator: boolean;
}

export interface PanelTabs {
  tab: Tab;
  queue: string | null;
  about: boolean;
  shown: boolean;
}

export type Tab = "chat" | "queue" | "about";

export interface PinnedView {
  user: string;
  pieces: Piece[];
  unpin: boolean;
}

export interface ComposerView {
  guest: boolean;
  disabled: boolean;
  placeholder: string;
  reply: string | null;
}

export interface PollOptionView {
  id: Json;
  text: string;
  count: string;
  fill: number | null;
  mine: boolean;
  win: boolean;
  right: boolean;
  wrong: boolean;
  enabled: boolean;
}

export interface PollView {
  id: Json;
  quiz: boolean;
  question: string;
  sub: string;
  collapsed: boolean;
  line: string | null;
  options: PollOptionView[];
  foot: string;
  winners: string | null;
  result: { text: string; right: boolean } | null;
  endNow: boolean;
  closeVoting: boolean;
  reveal: boolean;
  cancel: boolean;
  boardLink: string | null;
  board: {
    rows: { rank: string; name: string; what: string; me: boolean }[] | null;
    you: string | null;
    reset: boolean;
  } | null;
}

export interface EmotePickerView {
  channelTitle: string;
  channel: Emote[];
  global: Emote[];
}

export interface AboutView {
  description: LinkPart[];
  empty: boolean;
  links: [string, string][];
  canEdit: boolean;
}

export interface ModDrawerView {
  toggles: { label: string; key: string; on: boolean }[];
  slow: { value: string; label: string };
  pollLabel: string;
  pollEnabled: boolean;
  people: { team: PersonView[]; punished: PersonView[] } | null;
  log: string[];
}

export interface PersonView {
  name: string;
  what: string;
  action: { label: string; command: Command } | null;
}

export type RequestRow =
  | { kind: "toggle"; label: string; key: string; on: boolean }
  | {
      kind: "number";
      label: string;
      key: string;
      min: number;
      max: number;
      unit: string;
      value: string;
    }
  | { kind: "length"; options: [string, string][]; value: string }
  | { kind: "standardOnly"; on: boolean }
  | { kind: "minRole"; value: string };

export interface EmoteCell {
  emote: Emote;
  global: boolean;
  label: string;
}

export interface ToolsView {
  note: string | null;
  requests: RequestRow[] | null;
  commands: { name: string; what: string; command: Json }[] | null;
  emotes: {
    cells: EmoteCell[];
    admin: boolean;
    channelLabel: string;
    uploadLabel: string;
    busy: boolean;
  } | null;
}

export interface QueueItemView {
  id: Json;
  position: number | null;
  playing: boolean;
  past: boolean;
  next: boolean;
  cover: string;
  song: string;
  link: string;
  sub: string | null;
  chips: { text: string; kind: "" | "diff" | "next" }[];
  by: string;
  requester: { name: string; avatar: string } | null;
  note: string | null;
  more: boolean;
  oops: boolean;
}

export interface QueueView {
  open: boolean;
  summary: string | null;
  moderator: boolean;
  toggle: { label: string; command: Command } | null;
  canClear: boolean;
  rules: string;
  loading: boolean;
  playing: QueueItemView | null;
  items: QueueItemView[];
  empty: string | null;
  history: { label: string; items: QueueItemView[] } | null;
  note: { text: string; bad: boolean } | null;
  requestBox: { kind: "login" | "request" } | { kind: "closed"; text: string };
}

export interface CommandItemView {
  label: string;
  usage: string;
  description: string;
  kind: string | null;
}

export interface ChatterItemView {
  avatar: string;
  badge: Badge;
  name: string;
  online: boolean;
}

export interface ComposeContext {
  kind: "command" | "mention";
  query: string;
  start: number;
  end: number;
}

export type DropAsk =
  | { kind: "close" }
  | { kind: "commands"; matches: Json[] }
  | { kind: "chatters"; fields: Record<string, Json>; delayMs: number };

export interface ShownError {
  text: string;
  at: number;
  until: number | null;
  e: CommandError;
}

export interface PillView {
  text: string;
  title: string;
  state: "on" | "wait" | "behind";
  status: string | null;
  viewers: string | null;
}

export interface CardView {
  title: string;
  text: string;
  avatar: string | null;
  login: string | null;
  profile: string | null;
}

export interface UpNextCardView {
  label: string;
  when: string | null;
  title: string;
  chips: string[];
  by: string;
  requestedBy: { text: string; avatar: string } | null;
  cover: string;
  key: string;
}

export interface Phase {
  menu: boolean;
  started: boolean;
  finished: boolean;
  session: boolean;
  feedEnded: boolean;
  first: number | null;
  last: number | null;
}
