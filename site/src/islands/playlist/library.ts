// The playlists' data as BeatLeader's playlist API shapes it, and the rules ./lazy.ts passes in (crates/bsr-shell-library).

export interface Difficulty {
  name: string;
  characteristic?: string | null;
}

export interface Player {
  id?: string | null;
  name?: string;
  avatar?: string;
}

interface LeaderboardInfo {
  id?: string | null;
  songName?: string;
  subName?: string;
  author?: string;
  mapper?: string;
  coverImage?: string | null;
  difficultyName?: string;
  modeName?: string;
  stars?: number | null;
}

// A replay to watch: a replay playlist's item, or one difficulty's score of a map playlist's item (/scores).
export interface Entry {
  itemId?: number;
  difficulty?: string;
  mode?: string;
  scoreId?: number | string | null;
  replayType?: string;
  replayId?: number;
  replay?: string | null;
  hidden?: boolean;
  description?: string | null;
  accuracy?: number | null;
  pp?: number | null;
  endType?: number;
  fromFile?: boolean;
  player?: Player | null;
  leaderboard?: LeaderboardInfo;
}

export interface Item extends Entry {
  id: number;
  hash?: string;
  key?: string | null;
  songName?: string;
  levelAuthorName?: string;
  difficulties?: Difficulty[];
  // a map item's entries once /scores (or the page) answered; undefined until then
  entries?: Entry[];
  loading?: Promise<Entry[]> | null;
  failed?: boolean;
}

interface VoteOption {
  id: number;
  itemId: number;
  votes?: number | null;
}

export interface Vote {
  id: number;
  question?: string;
  active?: boolean;
  endedAt?: number | null;
  endsAt?: number | null;
  maxChoices?: number;
  allowChange?: boolean;
  voterCount?: number;
  resultsVisible?: boolean;
  results?: string;
  myChoices?: number[];
  options: VoteOption[];
}

interface Owner {
  id?: string;
  alias?: string;
  name?: string;
  avatar?: string;
}

export interface PlaylistData {
  id: number | null;
  local?: boolean;
  type?: string;
  title?: string;
  author?: string;
  description?: string;
  cover?: string;
  isPublic?: boolean;
  role?: string;
  owner?: Owner | null;
  itemCount?: number;
  revision?: number;
  source?: unknown;
  vote?: Vote | null;
  items: Item[];
}

// /v2/user/playlists' playlist, as "Add to playlist" uses it
export interface UserPlaylist {
  id: number;
  title?: string;
  role?: string;
  items: {
    id: number;
    replayType?: string;
    replayId?: number;
    description?: string | null;
  }[];
}

export type LocalRead =
  { id: string } | { playlist: PlaylistData; items: Item[] };

// /leaderboards/hash's answer
export interface MapBoards {
  song?: Record<string, unknown>;
  leaderboards?: Board[];
}

export interface Board {
  id: string;
  difficulty: {
    difficultyName: string;
    modeName: string;
    value?: number;
    mode?: number;
    stars?: number | null;
  };
}

export interface ReplayRef {
  replayType: string;
  id: number;
}

export interface HeaderView {
  cover: string;
  title: string;
  href: string | null;
  ownerShown: boolean;
  ownerHref: string | null;
  ownerAvatar: string | null;
  ownerName: string;
  visibility: {
    icon: string;
    label: string;
    public: boolean;
    enabled: boolean;
    title: string;
  };
  editor: boolean;
  copy: boolean;
  description: string;
  owner: boolean;
  canEdit: boolean;
  canEditItems: boolean;
}

type VoteControl =
  | { kind: "text"; text: string }
  | { kind: "submit"; label: string; enabled: boolean }
  | { kind: "takeBack"; enabled: boolean }
  | { kind: "end" };

export interface VoteBoxView {
  question: string;
  time: string;
  picks: string;
  voters: string;
  votesFinal: boolean;
  controls: VoteControl[];
  note: string | null;
}

export interface VoteOptionView {
  id: number;
  itemId: number;
  pick: {
    on: boolean;
    single: boolean;
    ghost: boolean;
    enabled: boolean;
    title: string;
  } | null;
  tally: { votes: number; percent: number; title: string } | null;
}

export type Edit =
  | { kind: "info"; title: string; description: string }
  | { kind: "visibility"; public: boolean }
  | { kind: "cover" }
  | { kind: "move"; item: number; after: number | null }
  | { kind: "remove"; item: number }
  | { kind: "note"; item: number; description: string };

export interface PickerRow {
  title: string;
  cover: string;
  details: string;
  in: boolean;
  rowTitle: string;
}

type Status = number | undefined;

export interface Library {
  readonly DIFFICULTY_MODES: readonly string[];
  difficultyMode(setting: unknown): string;
  readBplist(text: string, fileName: string): LocalRead;
  websiteUrl(host: string): string;
  difficultyBadge(
    difficulty: string | undefined,
    mode: string | null | undefined,
  ): [string, string | null];
  isGuid(id: string): boolean;
  readPath(id: string): string;
  openError(status: Status, guid: boolean): string;

  scoresPath(
    playlistId: string,
    itemIds: number[],
    pick: unknown,
    mode: string,
  ): string;
  pickScore<Score>(scores: Score[], pick: unknown): Score | undefined;
  boardPlan(
    boards: Board[],
    picked: Difficulty[],
    mode: string,
    own: Entry[],
  ): { board: Board; entry: Entry | null }[];
  boardEntry(
    itemId: number,
    song: unknown,
    board: Board,
    score: unknown,
  ): Entry;
  entryOrder(itemIds: number[], entries: Entry[]): Entry[];
  scoresFailedMessage(status: Status, pick: unknown): string;

  header(
    playlist: PlaylistData,
    opened: string,
    loggedIn: boolean,
    website: string,
  ): HeaderView;
  infoChange(
    titleInput: string,
    descriptionInput: string,
    title: string,
    description: string,
  ): [string, string] | null;
  noteChange(note: string, description: string): string | undefined;
  editRequest(edit: Edit): { method: string; path: string; body?: unknown };
  moved(
    count: number,
    from: number,
    target: number,
    after: boolean,
  ): { order: number[]; after: number | null } | null;
  isNextRevision(revision: number | undefined, answer: unknown): boolean;
  coverTooBig(bytes: number): boolean;
  errorText(status: Status, body: unknown, fallback: string): string;
  saveError(status: Status, body: unknown): string;
  copyMessage(skipped: unknown): string;
  copyError(status: Status, body: unknown): string;

  voteRunning(vote: Vote | null | undefined): boolean;
  votePath(
    playlistId: string,
    serverId: number,
    voteId: number,
    action?: string,
  ): string;
  voteTime(vote: Vote): string;
  togglePick(vote: Vote, picks: number[], option: number): number[];
  canPick(vote: Vote | null, loggedIn: boolean): boolean;
  hasVoted(vote: Vote): boolean;
  voteView(
    vote: Vote,
    picks: number[],
    viewer: {
      loggedIn: boolean;
      owner: boolean;
      canEdit: boolean;
      maps: boolean;
      busy: boolean;
    },
  ): { box: VoteBoxView; options: VoteOptionView[] };
  ballotMessage(count: number, voted: boolean): string;
  ballotError(status: Status, body: unknown): string;
  endError(status: Status, body: unknown): string;

  editablePlaylists<P>(list: P[]): P[];
  entryIndex(playlist: UserPlaylist, replay: ReplayRef): number | undefined;
  pickerRows(
    playlists: UserPlaylist[],
    replay: ReplayRef,
    website: string,
  ): PickerRow[];
  pickerNote(
    playlists: UserPlaylist[],
    replay: ReplayRef,
  ): { value: string; placeholder: string };
  noteHint(
    playlists: UserPlaylist[],
    replay: ReplayRef,
    saved: boolean,
  ): string;
  noteTargets(
    playlists: UserPlaylist[],
    replay: ReplayRef,
    note: string,
  ): [number, number][];
  addBody(replay: ReplayRef, note: string): unknown;
  createBody(title: string, replay: ReplayRef, note: string): unknown;
}

// src/app/settings/settings.ts's Settings, the keys the playlists read
export interface Settings {
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}
