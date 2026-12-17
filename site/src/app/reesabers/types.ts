// The ReeSabers setups' types, as the page and its islands keep them.

export type Source = "player" | "mine" | "none";
export type Origin = "link" | "player" | "mine";

export interface ShowControl {
  source: Source;
  playerOff: string | null;
}

export type Visibility = {
  mode: number;
  layerOverride: number | null;
} & Record<string, boolean | number | null>;

// whose visibility settings: a group's or a base game effect's
export type VisibilityOf = "group" | "effect";

export interface Group {
  presetId: number;
  fileId: number;
  colorSettings: Record<string, number>;
  tweaks: Record<string, number>;
  ignoreSmoothing: boolean;
  visibility: Visibility;
}

// a base game effect's VanillaVisibilityMode (EFFECT_MODES index) and Custom's visibility
export interface EffectSetting {
  mode: number;
  visibility: Visibility;
}

// BeatLeader's setup.preferences
export interface Preferences {
  effects: Record<string, EffectSetting>;
}

export interface Setup {
  version: number;
  equipped: Record<string, Group[]>;
  preferences?: Preferences;
}

export interface Effect {
  key: string;
  name: string;
  description: string;
  category: string;
  drawn: boolean;
}

export interface CopyHand {
  label: string;
  title: string;
  question: string | null;
  enabled: boolean;
}

export interface PresetFile {
  id: number;
  name?: string;
  rootType: number | null;
  link?: string;
}

export interface PresetRecord {
  id: number;
  name?: string;
  author?: string;
  files: PresetFile[];
  cover?: string | null;
}

export interface PresetEntry {
  presetId: number;
  fileId: number | null;
}

export interface Category {
  id: string;
  name: string;
  roots: number[];
  part: number;
  lists: string[];
  drawn: boolean;
  shown: boolean;
  note?: string;
}

export interface SetupList {
  key: string;
  category: string;
  name: string;
}

export interface BitName {
  bit: number;
  name: string;
}

export interface ScopeSpec {
  tab: string;
  categories: string[];
  lists: string[];
  parts: number;
  one: string;
  many: string;
}

// a setting's slider range and typed range (the mod's ColorTransformPicker / TweaksPicker)
export interface Input {
  key: string;
  label: string;
  slider: [number, number];
  field: [number, number];
  percent: boolean;
  types?: number[];
}

export interface Link {
  setup?: Setup;
  pending?: boolean;
  source?: Source;
  text: string;
}

export interface PlayerSetup {
  playerId: string;
  name: string;
  loading?: boolean;
  setup?: Setup;
  shown?: boolean;
  none?: boolean;
}

export type Shown =
  | { setup: Setup; from: Origin; wait?: undefined }
  | { wait: true; setup?: undefined; from?: undefined }
  | null;

export interface ProfileBody {
  setup: Setup;
  shown: boolean;
  updated: unknown;
  presets: unknown[];
}

export interface ProfileReply {
  change: "saved" | "cleared" | "loggedOut" | "unchanged";
  text: string;
  error: boolean;
  profile?: ProfileBody;
}

export type ProfileState =
  | { setup: Setup; shown: boolean; updated?: unknown; none?: undefined }
  | { none: true; setup?: undefined; shown?: undefined; updated?: undefined }
  | null;

export interface StatusState {
  link: Link | null;
  gameView: boolean;
  source: Source;
  player: PlayerSetup | null;
  mine: unknown;
  uploads: string[];
  slots: readonly unknown[] | null;
  failure: string;
  applyError: string;
  linkError: string;
  vivifyMap: boolean;
}

export interface Added {
  setup: Setup;
  showMine: boolean;
  message: string;
}

export interface PortalCard {
  id: number | null;
  name: string;
  owner: string;
  parts: number;
  cover: string | null;
  record: PresetRecord | null;
}

export type BrowsePage =
  | { cards: PortalCard[]; pages: number; error?: undefined }
  | { error: string; cards?: undefined; pages?: undefined };

export interface BrowseQuery {
  search: string;
  sort: string;
  order: "asc" | "desc";
  parts: number;
  tags: number;
  page: number;
}

export interface SetupModule {
  MAX_GROUPS: number;
  UNREADABLE_LINK: string;
  CATEGORIES: Category[];
  LISTS: SetupList[];
  PARTS: BitName[];
  TAGS: BitName[];
  ROOT_NAMES: string[];
  COLOR_TYPES: string[];
  COLOR_SOURCES: string[];
  COLOR_INPUTS: Input[];
  NOTES_COLOR: number;
  TWEAK_INPUTS: Input[];
  VISIBILITY_FLAGS: [string, string][];
  VISIBILITY_MODES: string[];
  VISIBILITY_ADVANCED: number;
  // per mode (VISIBILITY_MODES' order): the flags shown
  VISIBILITY_SHOWN: Record<VisibilityOf, string[][]>;
  VISIBILITY_LAYERS: string[];
  SOURCES: [Source, string][];
  SCOPES: ScopeSpec[];
  SAVING: string;
  KEPT: string;
  LINK_COPIED: string;
  SORTS: [string, string][];
  FILE_CACHE: number;
  EFFECTS: Effect[];
  EFFECT_MODES: [string, string][];
  EFFECT_CUSTOM: number;
  LOCAL_HINT: string;
  LOCAL_URL_INVALID: string;
  MAX_LOCAL_BYTES: number;
  readLocal(
    bytes: Uint8Array,
    fileName: string,
    url: string | null,
  ):
    | { record: PresetRecord; error?: undefined }
    | { error: string; record?: undefined };
  localRecordOf(record: unknown): PresetRecord | null;
  localOrigin(record: PresetRecord): string | null;
  addLocal(
    setup: Setup,
    record: PresetRecord,
    source: Source,
    link: Link | null,
  ): Added | { error: string };
  localUrl(
    text: string,
  ): { url: string; error?: undefined } | { error: string; url?: undefined };
  urlFileName(url: string): string;
  localUrlError(url: string, status: number | null, tooBig?: boolean): string;
  localMissing(record: PresetRecord | null | undefined): string;
  localNotKept(record: PresetRecord): string;
  localNotice(setup: Setup, presets: Map<number, PresetRecord>): string | null;
  localIds(setup: unknown): number[];
  copyOtherHand(setup: Setup, key: string): { setup?: Setup };
  copyHand(setup: Setup, key: string): CopyHand | null;
  effectTitle(key: string, mode: number): string;
  listOf(key: string): SetupList | null;
  categoryOf(id: string): Category | null;
  categoryOfRoot(rootType: unknown): Category | null;
  normalizeRecord(record: unknown): PresetRecord | null;
  normalizeSetup(document: unknown): Setup;
  isEmpty(setup: unknown): boolean;
  presetIds(setup: unknown): number[];
  newGroup(presetId: unknown, fileId: unknown): Group;
  encodeSetup(setup: Setup): string;
  parseReesetupParam(
    text: string | null,
  ): { source?: Source; setup?: Setup; unreadable?: boolean } | null;
  parseReesaberParam(text: string | null): PresetEntry[];
  setupFromPresets(
    entries: PresetEntry[],
    presets: Map<number, PresetRecord>,
  ): Setup;
  filesFor(
    preset: PresetRecord | null | undefined,
    listKey: string,
  ): PresetFile[];
  saveHint(message: string): string;
  sourceOf(link: Link | null, setting: unknown): Source;
  showControl(
    source: Source,
    gameView: boolean,
    player: PlayerSetup | null,
  ): ShowControl;
  effective(
    link: Link | null,
    gameView: boolean,
    source: Source,
    player: PlayerSetup | null,
    mine: unknown,
  ): Origin | "wait" | null;
  readLink(params: URLSearchParams): {
    link: Link | null;
    entries: PresetEntry[];
    error: string;
  };
  resolveLink(
    link: Link,
    entries: PresetEntry[],
    presets: Map<number, PresetRecord>,
  ): { link: Link; error: string };
  autoOpens(
    link: Link | null,
    fromPlayer: boolean,
    slots: readonly { list: string; drawn: boolean }[],
  ): string[];
  mirrorGroup(
    setup: Setup,
    key: string,
    index: number,
  ): { setup?: Setup; error?: string };
  addFile(
    setup: Setup,
    record: PresetRecord,
    fileId: number,
    lists: string[],
    source: Source,
    link: Link | null,
  ): Added;
  saveReply(status: number | null, text: string): ProfileReply;
  removeReply(status: number | null, text: string): ProfileReply;
  loadProfile(
    status: number | null,
    text: string,
  ):
    | { profile: (ProfileBody | { none: true }) | null; loggedOut?: undefined }
    | { loggedOut: true; profile?: undefined };
  playerSetup(status: number | null, text: string): ProfileBody | null;
  profileLine(profile: ProfileState, supporter: boolean): string;
  statusLines(
    tab: string,
    state: StatusState,
  ): { status: string; errors: string; note: string };
  playerLine(
    player: PlayerSetup | null,
    gameView: boolean,
    presets: Map<number, PresetRecord>,
  ): { text: string; copy: boolean };
  mineNote(
    link: Link | null,
    gameView: boolean,
    source: Source,
    player: PlayerSetup | null,
    mine: unknown,
  ): { text: string; showMine: boolean } | null;
  recordError(
    presetId: number,
    status?: number | null,
    error?: string | null,
  ): string;
  fileError(
    link: string,
    status?: number | null,
    error?: string | null,
  ): string;
  browseError(status?: number | null, error?: string | null): string;
  browseUrl(api: string, tab: string, query: BrowseQuery): string;
  browsePage(text: string): BrowsePage;
  leaveOut(
    setup: unknown,
    missing: Map<number, string>,
    known: Iterable<number>,
  ): { setup: Setup; errors: string[] };
  firstSaber(slots: readonly unknown[]): number | null;
}
