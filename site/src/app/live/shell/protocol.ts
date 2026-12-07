import { json, parse, wasm } from "./package.ts";
import type {
  Json,
  Section,
  ReplayInfo,
  PlayerCall,
  RecordingSummary,
  Taken,
} from "./types.ts";

const PROTOCOL = parse(wasm.protocol_tables());
const SECTION: {
  info: number;
  frames: number;
  notes: number;
  walls: number;
  heights: number;
  pauses: number;
  end: number;
  menu: number;
} = PROTOCOL.SECTION;
export const END_TYPES: string[] = PROTOCOL.END_TYPES;
export const LIVE_SOCKET: string = PROTOCOL.LIVE_SOCKET;
export const MENU_DIFFICULTY_FILE: string = PROTOCOL.MENU_DIFFICULTY_FILE;

export class Incomplete extends Error {}

const viewBytes = (v: DataView) =>
  new Uint8Array(v.buffer, v.byteOffset, v.byteLength);
// a float read from the bytes crosses NaN and the infinities as their text (JSON has none)
const FLOATS = [
  "jumpDistance",
  "height",
  "startTime",
  "failTime",
  "speed",
  "firstTime",
  "lastTime",
];
function floats<T>(o: T): T {
  if (o)
    for (const k of FLOATS)
      if (typeof (o as Json)[k] === "string")
        (o as Json)[k] = Number((o as Json)[k]);
  return o;
}
const sectionOf = (s: Json): Section => {
  floats(s);
  if (s.info) floats(s.info);
  return s;
};

export function readInfo(v: DataView, p: number): [ReplayInfo, number] {
  const r = parse(wasm.read_info(viewBytes(v), p));
  if (r.incomplete) throw new Incomplete();
  return [floats(r.info), r.end];
}

export function walkSections(
  bytes: Uint8Array,
  from = 0,
): { sections: Section[]; used: number } {
  const r = parse(wasm.walk_sections(bytes, from));
  if (r.error !== undefined) throw new Error(r.error);
  r.sections.forEach(sectionOf);
  return r;
}

export function callsOf(
  [meta, all]: [string, Uint8Array],
  infos?: ReplayInfo[],
): PlayerCall[] {
  let k = 0;
  return parse(meta).map((m: Json) => {
    const bytes = all.slice(m.at, m.at + m.length);
    floats(m);
    if (m.info) floats(m.info);
    if (m.kind === "info")
      return { kind: "info", bytes, info: infos ? infos[k++] : m.info };
    if (m.kind === "frames")
      return { kind: "frames", bytes, count: m.count, lastTime: m.lastTime };
    if (m.kind === "events")
      return { kind: "events", type: m.type, bytes, count: m.count };
    return {
      kind: "end",
      bytes,
      info: infos ? infos[k++] : m.info,
      endType: m.endType,
      failTime: m.failTime,
      shouldUpload: m.shouldUpload,
    };
  });
}

export function playerCalls(
  bytes: Uint8Array,
  sections: Section[],
): PlayerCall[] {
  const plain = sections.map(({ info, ...s }) => s);
  const infos = sections
    .filter((s) => s.type === SECTION.info || s.type === SECTION.end)
    .map((s) => s.info as ReplayInfo);
  return callsOf(
    wasm.player_calls(bytes, json(plain)) as [string, Uint8Array],
    infos,
  );
}

export interface MirrorRec {
  id: Json;
  summary: RecordingSummary | null;
  length: number;
  taken: number;
  finished: boolean;
}

export interface MirrorState {
  rec: MirrorRec | null;
  awaiting: number;
  dump: boolean;
  generation: number;
}

export function taken(
  t: [number, string, number, Uint8Array] | undefined,
): Taken | null {
  return t
    ? { generation: t[0], id: parse(t[1]), from: t[2], bytes: t[3] }
    : null;
}

/** The page's copy of the channel's recording (PROTOCOL 1.3's merge rule). */
export class RecordingMirror {
  core = new wasm.LiveMirror();
  started(summary: Json) {
    this.core.started(json(summary));
  }
  ended(summary?: Json) {
    this.core.ended(json(summary));
  }
  joined(summary: Json, fresh = false) {
    this.core.joined(json(summary), !!fresh);
  }
  resumeRequest(): { recordingId?: Json; fromOffset?: number } {
    return parse(this.core.resume_request());
  }
  header(msg: Json) {
    this.core.header(json(msg));
  }
  binary(bytes: Uint8Array): "dump" | "dropped" | "pending" | "live" {
    return this.core.binary(bytes) as "dump" | "dropped" | "pending" | "live";
  }
  take(): Taken | null {
    return taken(
      this.core.take() as [number, string, number, Uint8Array] | undefined,
    );
  }
  get state(): MirrorState {
    return parse(this.core.state());
  }
  get rec(): MirrorRec | null {
    return this.state.rec;
  }
  get generation(): number {
    return this.state.generation;
  }
}

export function liveSocketUrl(params: URLSearchParams): {
  url: string;
  dev: boolean;
  ignored: boolean;
} {
  return parse(
    wasm.live_socket_url(
      params.get("liveSocket") ?? undefined,
      params.get("as") ?? undefined,
    ),
  );
}

export const livePlayerId = (value: unknown): string | null =>
  wasm.live_player_id(String(value || "")) ?? null;

export const backoffMs = (n: number, random = Math.random()): number =>
  wasm.backoff_ms(n, random);

/** offset = server ts - (send + rtt / 2) of the lowest-rtt sample among the last `keep` pings. */
export class ClockOffset {
  core: InstanceType<typeof wasm.LiveClockOffset>;
  constructor(keep = 6) {
    this.core = new wasm.LiveClockOffset(keep);
  }
  add(sent: number, received: number, serverTs: number) {
    this.core.add(sent, received, serverTs);
  }
  get best(): { rtt: number; offset: number } | null {
    return parse(this.core.best());
  }
  get offset(): number {
    return this.core.offset();
  }
}

/** The server allows 30 commands per 10 s per connection. */
export class CommandBudget {
  core: InstanceType<typeof wasm.LiveCommandBudget>;
  constructor(max = 25, windowMs = 10000) {
    this.core = new wasm.LiveCommandBudget(max, windowMs);
  }
  wait(now: number): number {
    return this.core.wait(now);
  }
  use(now: number) {
    this.core.spend(now);
  }
}

const STEPS = [null, "hold", "resume", "seek"] as const;

export function liveStep({
  t: time,
  edge,
  finished = false,
  following = true,
  holding = false,
  delay = 2,
  low = 0.25,
  catchUp = 4,
}: {
  t: number;
  edge: number | null | undefined;
  finished?: boolean;
  following?: boolean;
  holding?: boolean;
  delay?: number;
  low?: number;
  catchUp?: number;
}): { action: "hold" | "resume" | "seek" | null; to?: number } {
  const [code, to] = wasm.live_step(
    time,
    edge ?? undefined,
    !!finished,
    !!following,
    !!holding,
    delay,
    low,
    catchUp,
  );
  return code === 3 ? { action: "seek", to } : { action: STEPS[code] };
}

const INFO_STRINGS = [
  "version",
  "gameVersion",
  "timestamp",
  "playerID",
  "playerName",
  "platform",
  "trackingSystem",
  "hmd",
  "controller",
  "hash",
  "songName",
  "mapper",
  "difficulty",
  "mode",
  "environment",
  "modifiers",
];

/** Strings as i32 byte length + UTF-8. */
export function encodeInfo(info: Json): Uint8Array {
  const strings = INFO_STRINGS.map((k) =>
    String(info[k] == null ? "" : info[k]),
  );
  const f = (x: unknown) => +(x as number) || 0;
  const numbers = Float64Array.of(
    info.score | 0,
    f(info.jumpDistance),
    f(info.height),
    f(info.startTime),
    f(info.failTime),
    f(info.speed),
  );
  return wasm.encode_info(json(strings), numbers, !!info.leftHanded);
}

export function menuMap(
  environmentName: string,
  player: { id?: unknown; name?: unknown } = {},
) {
  const [info, difficulty, replayInfo, infoBytes] = wasm.menu_map(
    environmentName || "",
    String(player.id || ""),
    String(player.name || ""),
  );
  return {
    info: info as Uint8Array,
    difficulty: difficulty as Uint8Array,
    replayInfo: parse(replayInfo) as ReplayInfo,
    infoBytes: infoBytes as Uint8Array,
  };
}

export const rebaseFrames = (records: Uint8Array, t0: number): Uint8Array =>
  wasm.rebase_frames(records, t0);

export const recordingMap = (
  summary: Json,
): {
  hash: string;
  mode: string;
  difficulty: string;
  jumpDistance: number;
} | null => parse(wasm.recording_map(json(summary)));
export const sameRecordingMap = (a: Json, b: Json): boolean =>
  wasm.same_recording_map(json(a), json(b));
export const upNextKey = (u: Json): string | null =>
  wasm.up_next_key(json(u)) ?? null;
export const upNextMatches = (u: Json, summary: Json): boolean =>
  wasm.up_next_matches(json(u), json(summary));
export const countdownText = (startsAt: unknown, now: number): string =>
  wasm.countdown_text(typeof startsAt === "number" ? startsAt : undefined, now);
