import { json, parse, wasm } from "./package.ts";
import type {
  Json,
  UpNextCardView,
  PillView,
  CardView,
  Phase,
} from "./types.ts";

export interface Prefetch {
  key: string;
  hash: string;
  mode: string;
  difficulty: string | null;
}

export type UpNextMoment = "menu" | "loading" | "starting";
export type NextPhase = "wait" | "menu" | "map" | `card:${string}`;
export type PlanAction = "nothing" | "stageMap" | "stageMenu" | "dropStaged";
export type ActivityAction =
  | "nothing"
  | "plan"
  | "render"
  | "loadMap"
  | "finishThenPlan"
  | "waitForScene"
  | "loadMenu"
  | `card:${string}`;
export type GoLiveAction = "loadMap" | "loadMenu" | "seek" | "nothing";
export type ToggleAction =
  "notLive" | "goLive" | "flipIntent" | "pause" | "resume";

export const upNextChange = (
  u: Json,
  next: Prefetch | null,
  recording: Json,
): { kind: "prefetch"; next: Prefetch } | { kind: "drop" } | { kind: "keep" } =>
  parse(wasm.up_next_change(json(u), json(next), json(recording)));
export const prefetchMatches = (
  next: Prefetch | null,
  summary: Json,
): boolean => wasm.prefetch_matches(json(next), json(summary));
export const upNextCard = (
  value: Json,
  lastValue: Json,
  moment: UpNextMoment | null,
  now: number,
): UpNextCardView | null =>
  parse(
    wasm.up_next_card(json(value), json(lastValue), moment ?? undefined, now),
  );

const VIEW = parse(wasm.view_tables());
export const APPLY_LEAD: number = VIEW.APPLY_LEAD;
export const JOIN_ENV_WAIT_MS: number = VIEW.JOIN_ENV_WAIT_MS;

export const pill = (input: {
  reconnecting: boolean;
  load: {
    menu: boolean;
    started: boolean;
    keepCanvas: boolean;
    finished: boolean;
    edge: number | null;
  } | null;
  sinceEnd: number | null;
  endType: string | null;
  following: boolean;
  delay: number;
  t: number;
  newer: boolean;
  inMenu: boolean;
  status: string | null;
  viewers: number | null;
}): PillView => parse(wasm.pill(json(input)));
export const card = (
  kind: string,
  detail: string,
  name: string,
  playerId: string,
  you: Json,
  channel: Json,
  profile: Json,
): CardView =>
  parse(
    wasm.card(
      kind,
      String(detail ?? ""),
      String(name),
      String(playerId),
      json(you),
      json(channel),
      json(profile),
    ),
  );
export const refusalCard = (error: unknown): string =>
  wasm.refusal_card(String(error || ""));
export const holdText = (input: {
  holding: boolean;
  userPaused: boolean;
  reconnecting: boolean;
  pausedByStreamer: boolean;
  nextMapComing: boolean;
  name: string;
}): string | null => wasm.hold_text(json(input)) ?? null;
export const loadingText = (
  menu: boolean,
  replayReady: boolean,
  mapReady: boolean,
  reconnecting: boolean,
): string =>
  wasm.loading_text(!!menu, !!replayReady, !!mapReady, !!reconnecting);
export const liveDelay = (param: string | null): number =>
  wasm.live_delay(param ?? undefined);
export const channelName = (
  channel: Json,
  profile: Json,
  playerId: string,
): string => wasm.channel_name(json(channel), json(profile), String(playerId));
export const showsChannel = (
  id: unknown,
  playerId: unknown,
  opened: unknown,
): boolean => wasm.shows_channel(String(id), String(playerId), String(opened));
export const resolvedSearch = (search: string, playerId: string): string =>
  wasm.resolved_search(search, String(playerId));
export const upNextMoment = (
  card: boolean,
  load: Json,
  session: boolean,
  over: boolean,
): UpNextMoment | null =>
  (wasm.up_next_moment(!!card, json(load), !!session, !!over) as
    UpNextMoment | undefined) ?? null;
export const isCurrent = (
  load: { recordingId?: Json; generation?: number } | null | undefined,
  summary: Json,
  mirrorGeneration: number,
): boolean =>
  !!load &&
  wasm.is_current(
    json(load.recordingId),
    load.generation ?? 0,
    json(summary),
    mirrorGeneration,
  );
export const isNewer = (recording: Json, current: boolean): boolean =>
  wasm.newer(json(recording), !!current);
export const menuScene = (
  nextScene: string | null | undefined,
  lastScene: string | null | undefined,
): string => wasm.menu_scene(nextScene || undefined, lastScene || undefined);
export const menuAfter = (
  inter: { rec: Json; messages: number; over: boolean } | null,
  recordingId: Json,
): boolean =>
  recordingId !== undefined && wasm.menu_after(json(inter), json(recordingId));
export const packOfRecording = (
  announced: string | null | undefined,
  sameMap: boolean,
  loaded: string | null | undefined,
): string | null =>
  wasm.pack_of_recording(
    announced || undefined,
    !!sameMap,
    loaded ?? undefined,
  ) ?? null;
export const mapReady = (
  staged: boolean,
  fromFirst: boolean,
  delay: number,
): number => wasm.map_ready(!!staged, !!fromFirst, delay);
export const feedReady = (
  info: boolean,
  first: number | null,
  last: number | null,
  ready: number,
  ended: boolean,
): boolean =>
  wasm.feed_ready(
    !!info,
    first ?? undefined,
    last ?? undefined,
    ready,
    !!ended,
  );
export const menuReady = (first: number | null, last: number | null): boolean =>
  wasm.menu_ready(first ?? undefined, last ?? undefined);
export const startAt = (
  first: number | null,
  last: number | null,
  fromFirst: boolean,
  feedEnded: boolean,
  delay: number,
): number =>
  wasm.start_at(
    first ?? undefined,
    last ?? undefined,
    !!fromFirst,
    !!feedEnded,
    delay,
  );
export const clampSeek = (
  time: number,
  first: number | null,
  last: number | null,
  feedEnded: boolean,
  delay: number,
): number =>
  wasm.clamp_seek(
    time,
    first ?? undefined,
    last ?? undefined,
    !!feedEnded,
    delay,
  );
export const seeked = (
  time: number,
  first: number | null,
  last: number | null,
  delay: number,
  finished: boolean,
): { following: boolean; unfinish: boolean } | null =>
  parse(
    wasm.seeked(time, first ?? undefined, last ?? undefined, delay, !!finished),
  );
export const endReached = (
  time: number,
  last: number | null,
  feedEnded: boolean,
  finished: boolean,
): boolean =>
  wasm.end_reached(time, last ?? undefined, !!feedEnded, !!finished);
export const gaveUp = (now: number, dueSince: number): boolean =>
  wasm.gave_up(now, dueSince);
export const phaseEnded = (
  playing: Phase | null,
  following: boolean,
  over: boolean,
  time: number,
): boolean => wasm.phase_ended(json(playing), !!following, !!over, time);
export const nextPhase = (
  playingMenu: boolean,
  menuAfter: boolean,
  newer: boolean,
  offline: boolean,
  sinceEnd: number,
): NextPhase =>
  wasm.next_phase(
    !!playingMenu,
    !!menuAfter,
    !!newer,
    !!offline,
    sinceEnd,
  ) as NextPhase;
export const plan = (input: {
  following: boolean;
  channel: boolean;
  noSwap: boolean;
  playing: Phase | null;
  staged:
    | { kind: "menu"; pack: string | null }
    | { kind: "map"; newer: boolean }
    | null;
  newer: boolean;
  newerUnstaged: boolean;
  newerPack: string | null;
  menuAfter: boolean;
  menuPack: string | null;
  loadedPack: string | null;
}): PlanAction => wasm.plan(json(input)) as PlanAction;
export const showActivity = (input: {
  activity: string | null;
  recordingOpen: boolean;
  recordingPlays: boolean;
  recordingEnded: boolean;
  loaded: boolean;
  playing: Phase | null;
  joined: boolean;
  following: boolean;
  sceneComing: boolean;
  missing: boolean;
}): { hideCard: boolean; action: ActivityAction } =>
  parse(wasm.show_activity(json(input)));
export const goLive = (
  activity: string | null,
  newer: boolean,
  playing: Phase | null,
): GoLiveAction =>
  wasm.go_live(activity ?? undefined, !!newer, json(playing)) as GoLiveAction;
export const togglePlay = (
  playing: Phase | null,
  holding: boolean,
  songPlaying: boolean,
): ToggleAction =>
  wasm.toggle_play(json(playing), !!holding, !!songPlaying) as ToggleAction;
