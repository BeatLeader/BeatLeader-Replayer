// Players own replay state; views are inexpensive camera placements referring to those players.
import {
  validateSettings,
  validateSource,
  validateTransport,
  type Source,
  type Transport,
} from "../embed/embed.ts";
import type { Values } from "../settings/settings.ts";
import { streaming, type LiveStart } from "./live-start.ts";

export { streaming, type LiveStart };

const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const own = (value: object, key: string) =>
  Object.prototype.hasOwnProperty.call(value, key);
const text = (value: unknown, name: string): string => {
  if (typeof value !== "string" || !value.trim() || value.length > 128)
    throw new Error(
      `${name} must be a nonempty string, at most 128 characters`,
    );
  return value;
};
const number = (value: unknown, name: string, min: number, max: number) => {
  if (
    !Number.isFinite(value) ||
    (value as number) < min ||
    (value as number) > max
  )
    throw new Error(`${name} must be ${min}..${max}`);
  return value as number;
};
function keys(
  value: unknown,
  allowed: readonly string[],
  name: string,
): asserts value is Record<string, unknown> {
  if (!object(value)) throw new Error(`${name} must be an object`);
  for (const key of Object.keys(value))
    if (!allowed.includes(key)) throw new Error(`unknown ${name} field ${key}`);
}
// TournamentAssistant's counts when a live stream was joined mid-song.
export const SCORE_BASE = [
  "songPosition",
  "notesMissed",
  "badCuts",
  "bombHits",
  "wallHits",
  "maxCombo",
] as const;
export type ScoreBase = Partial<Record<(typeof SCORE_BASE)[number], number>>;

export type Layout = "auto" | "grid" | "row" | "column" | "rows" | "columns";
const LAYOUTS: readonly string[] = [
  "auto",
  "grid",
  "row",
  "column",
  "rows",
  "columns",
];
// [x, y, width, height] in normalized canvas coordinates
export type Rect = [number, number, number, number];

export interface ViewCamera {
  mode: "pov" | "raw" | "free";
  px?: number;
  py?: number;
  pz?: number;
  rx?: number;
  ry?: number;
  fov?: number;
}

export interface PlayerSpec {
  id: string;
  source?: Source | null;
  name?: string;
  avatarUrl?: string;
  color?: string;
  offsetSeconds?: number;
  settings?: Values;
  side?: number;
  platformIds?: string[];
  scoreBase?: ScoreBase;
}

export interface ViewSpec {
  id: string;
  player: string;
  rect?: Rect;
  visible?: boolean;
  camera?: ViewCamera;
  renderScale?: number;
  waitingText?: string;
  background?: string;
  textColor?: string;
}

export interface CompositorConfig {
  players?: PlayerSpec[];
  views?: ViewSpec[] | null;
  layout?: Layout;
  focus?: string | null;
  audio?: string | null;
  settings?: Values;
  transport?: Transport;
  showNames?: boolean;
  scores?: { rateHz: number };
  enabled?: boolean;
  liveStart?: LiveStart;
}

export type Placed = ViewSpec & { rect: Rect };

function unique(items: { id: string }[], name: string) {
  if (new Set(items.map((p) => p.id)).size !== items.length)
    throw new Error(`duplicate ${name} id`);
}

export function validateCompositor(
  value: unknown,
  base: string,
): CompositorConfig {
  keys(
    value,
    [
      "players",
      "views",
      "layout",
      "focus",
      "audio",
      "settings",
      "transport",
      "showNames",
      "scores",
      "enabled",
      "liveStart",
    ],
    "compositor",
  );
  const out: Record<string, unknown> = { ...value };
  for (const key of ["enabled", "showNames"])
    if (own(out, key) && typeof out[key] !== "boolean")
      throw new Error(`${key} must be a boolean`);
  if (own(out, "settings")) out.settings = validateSettings(out.settings);
  if (own(out, "transport")) out.transport = validateTransport(out.transport);
  if (own(out, "players")) {
    if (!Array.isArray(out.players) || out.players.length > 8)
      throw new Error(
        "compositor.players must be an array of at most 8 players",
      );
    const players = (out.players as unknown[]).map((spec) => {
      keys(
        spec,
        [
          "id",
          "source",
          "name",
          "avatarUrl",
          "color",
          "offsetSeconds",
          "settings",
          "side",
          "platformIds",
          "scoreBase",
        ],
        "player",
      );
      const player: Record<string, unknown> = {
        ...spec,
        id: text(spec.id, "player.id"),
      };
      if (own(spec, "source"))
        player.source = validateSource(spec.source, base);
      const source = player.source as Source | null | undefined;
      if (
        source &&
        ![
          "tarf",
          "link",
          "files",
          "score",
          "preview",
          "taLive",
          "live",
        ].includes(source.kind)
      )
        throw new Error("unsupported compositor source");
      if (own(spec, "settings"))
        player.settings = validateSettings(spec.settings);
      if (
        own(spec, "platformIds") &&
        (!Array.isArray(spec.platformIds) ||
          spec.platformIds.some((id) => typeof id !== "string"))
      )
        throw new Error("platformIds must be an array of strings");
      if (own(spec, "side")) number(spec.side, "side", 0, 7);
      if (own(spec, "offsetSeconds"))
        number(spec.offsetSeconds, "offsetSeconds", -86400, 86400);
      for (const key of ["name", "avatarUrl", "color"])
        if (own(spec, key) && typeof spec[key] !== "string")
          throw new Error(`${key} must be a string`);
      if (own(spec, "scoreBase")) {
        const scoreBase = spec.scoreBase;
        keys(scoreBase, SCORE_BASE, "scoreBase");
        for (const key of Object.keys(scoreBase))
          number(scoreBase[key], `scoreBase.${key}`, 0, 1e9);
      }
      return player as unknown as PlayerSpec;
    });
    unique(players, "player");
    out.players = players;
  }
  if (own(out, "views")) {
    if (!Array.isArray(out.views) || out.views.length > 16)
      throw new Error(
        "compositor.views must be an array of at most 16 perspectives",
      );
    const views = (out.views as unknown[]).map((spec) => {
      keys(
        spec,
        [
          "id",
          "player",
          "rect",
          "visible",
          "camera",
          "renderScale",
          "waitingText",
          "background",
          "textColor",
        ],
        "view",
      );
      const view = {
        ...spec,
        id: text(spec.id, "view.id"),
        player: text(spec.player, "view.player"),
      };
      if (own(spec, "visible") && typeof spec.visible !== "boolean")
        throw new Error("view.visible must be a boolean");
      if (own(spec, "renderScale"))
        number(spec.renderScale, "renderScale", 0.1, 2);
      if (
        own(spec, "waitingText") &&
        (typeof spec.waitingText !== "string" || spec.waitingText.length > 200)
      )
        throw new Error(
          "view.waitingText must be a string, at most 200 characters",
        );
      for (const key of ["background", "textColor"])
        if (
          own(spec, key) &&
          (typeof spec[key] !== "string" ||
            (typeof CSS !== "undefined" && !CSS.supports("color", spec[key])))
        )
          throw new Error(`view.${key} must be a CSS colour`);
      if (own(spec, "rect")) {
        const rect = spec.rect;
        if (!Array.isArray(rect) || rect.length !== 4)
          throw new Error(
            "rect must be [x, y, width, height] in normalized canvas coordinates",
          );
        rect.forEach((n, i) => number(n, `rect[${i}]`, 0, 1));
        if (!(rect[2] > 0 && rect[3] > 0))
          throw new Error("rect dimensions must be positive");
        if (rect[0] + rect[2] > 1.000001 || rect[1] + rect[3] > 1.000001)
          throw new Error("rect must fit inside the canvas");
      }
      if (own(spec, "camera")) {
        const camera = spec.camera;
        keys(camera, ["mode", "px", "py", "pz", "rx", "ry", "fov"], "camera");
        if (!["pov", "raw", "free"].includes(camera.mode as string))
          throw new Error("camera.mode must be pov, raw or free");
        for (const key of ["px", "py", "pz", "rx", "ry"])
          if (own(camera, key))
            number(camera[key], `camera.${key}`, -10000, 10000);
        if (own(camera, "fov")) number(camera.fov, "camera.fov", 10, 150);
      }
      return view as unknown as ViewSpec;
    });
    unique(views, "view");
    out.views = views;
  }
  if (own(out, "layout") && !LAYOUTS.includes(out.layout as string))
    throw new Error("layout must be auto, grid, row, column, rows or columns");
  for (const key of ["focus", "audio"])
    if (own(out, key) && out[key] !== null) text(out[key], key);
  if (own(out, "scores")) {
    const scores = out.scores;
    keys(scores, ["rateHz"], "scores");
    number(scores.rateHz, "scores.rateHz", 0, 60);
  }
  if (own(out, "liveStart")) {
    const start = out.liveStart;
    keys(start, ["waitForAll", "waitSeconds"], "liveStart");
    if (typeof start.waitForAll !== "boolean")
      throw new Error("liveStart.waitForAll must be a boolean");
    if (own(start, "waitSeconds"))
      number(start.waitSeconds, "liveStart.waitSeconds", 1, 60);
  }
  return out as CompositorConfig;
}

// Layout is independent of browser pixel rounding; explicit rectangles override the grid.
export function placements(
  views: ViewSpec[],
  layout: Layout = "auto",
  focus: string | null = null,
  players: PlayerSpec[] = [],
  aspect = 16 / 9,
): Placed[] {
  const visible = views.filter(
    (v) => v.visible !== false && (!focus || v.id === focus),
  );
  if (focus) return visible.map((v) => ({ ...v, rect: [0, 0, 1, 1] }));
  const fill = (items: ViewSpec[], region: Rect, mode: string): Placed[] => {
    let columns =
      mode === "column"
        ? 1
        : mode === "row"
          ? items.length
          : Math.ceil(Math.sqrt(items.length));
    if (mode === "fit") {
      let best = -1;
      for (let n = 1; n <= items.length; n++) {
        const w = (region[2] * aspect) / n,
          h = region[3] / Math.ceil(items.length / n);
        const area = Math.min(w, (h * 16) / 9) ** 2;
        if (area > best) {
          best = area;
          columns = n;
        }
      }
    }
    const rows = Math.ceil(items.length / (columns || 1));
    return items.map((v, i) => ({
      ...v,
      rect: v.rect || [
        region[0] + ((i % columns) / columns) * region[2],
        region[1] + (Math.floor(i / columns) / rows) * region[3],
        region[2] / columns,
        region[3] / rows,
      ],
    }));
  };
  const sideOf = (v: ViewSpec) =>
    players.find((p) => p.id === v.player)?.side ?? 0;
  const sides = [...new Set(visible.map(sideOf))].sort((a, b) => a - b);
  if (sides.length > 1 && ["auto", "rows", "columns"].includes(layout)) {
    const groups = sides.map((side) =>
      visible.filter((v) => sideOf(v) === side),
    );
    const rows =
      layout === "rows" ||
      (layout === "auto" && groups.every((g) => g.length === 3));
    return groups.flatMap((group, i) =>
      fill(
        group,
        rows
          ? [0, i / groups.length, 1, 1 / groups.length]
          : [i / groups.length, 0, 1 / groups.length, 1],
        "fit",
      ),
    );
  }
  return fill(
    visible,
    [0, 0, 1, 1],
    layout === "columns" ? "row" : layout === "rows" ? "column" : layout,
  );
}

export interface LiveState {
  first: number | null;
  edge: number | null;
  delay: number;
  status?: string;
  ended?: boolean;
  pauseEvents?: { timeSeconds: number; paused: boolean }[];
  // The song time to play now when the stream measures its own buffer (TA live)
  target?(now?: number): number | null;
}

export interface LivePlayer {
  ready: boolean;
  offset: number;
  live?: LiveState | null;
}

// The slowest streaming edge holds the clock; an ended stream only bounds the end it plays to. The target is the
// shared time every stream can keep up with: each one's own target (or edge less delay), the earliest of them.
export function liveBounds<P extends LivePlayer>(
  entries: P[],
  now?: number,
): {
  active: P[];
  edge: number | null;
  delay: number;
  end: number | null;
  target: number | null;
} {
  const active = entries.filter(streaming);
  const done = entries.filter(
    (p) => p.live!.ended && Number.isFinite(p.live!.edge),
  );
  const targetOf = (p: P) => {
    const edge = p.live!.edge ?? 0;
    const own = p.live!.target?.(now) ?? edge - p.live!.delay;
    return Math.min(own, edge - LIVE_HOLD - 0.05) - p.offset;
  };
  return {
    active,
    edge: active.length
      ? Math.min(...active.map((p) => (p.live!.edge ?? 0) - p.offset))
      : null,
    delay: Math.max(0, ...active.map((p) => p.live!.delay)),
    end: done.length
      ? Math.max(...done.map((p) => p.live!.edge! - p.offset))
      : null,
    target: active.length ? Math.min(...active.map(targetOf)) : null,
  };
}

// The shared clock holds this close to the slowest stream's newest frame
export const LIVE_HOLD = 0.1;

// Without a configured audio owner: the first usable player; a live owner is kept while it is loaded and its map streams.
export function autoOwner<P extends LivePlayer>(
  usable: P[],
  current: P | null,
  mapOf: (player: P) => string,
): P | null {
  if (!usable.every((p) => p.live)) return usable[0];
  const active = usable.filter(streaming);
  const kept = current && usable.includes(current) ? current : null;
  if (!active.length) return kept || usable[0] || null;
  return kept?.ready && active.some((p) => mapOf(p) === mapOf(kept))
    ? kept
    : active[0];
}

interface LegacyPlayer {
  id: string;
  name?: string;
  avatarUrl?: string;
  color?: string;
  offsetSeconds?: number;
  side?: number;
  platformIds?: string[];
  playerId?: string | number;
  tarfPath?: string;
  settings?: Record<string, unknown>;
  visible?: boolean;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  masterVolume?: number;
  hitsoundVolume?: number;
  lights?: string;
  backgroundColor?: string;
  hidePlatform?: boolean;
}

// ChroViewer packets stay accepted on the compositor entry point.
export function legacyCompositor(
  message: Record<string, unknown>,
  base: string,
): { compositor?: CompositorConfig; transport?: Transport } | null {
  if (message.version !== 1)
    throw new Error("unsupported compositor message version");
  if (message.type === "beatkhana:replay-compositor-transport")
    return {
      transport: validateTransport({
        playing: message.playing,
        time: message.time,
        rate: message.rate,
      }),
    };
  if (
    ![
      "beatkhana:replay-compositor-config",
      "beatkhana:multiview-config",
    ].includes(message.type as string)
  )
    return null;
  const live = message.type === "beatkhana:multiview-config";
  const sent = (message.players || []) as LegacyPlayer[];
  const players: Record<string, unknown>[] = sent.map((p) => ({
    id: p.id,
    name: p.name || p.id,
    avatarUrl: p.avatarUrl,
    color: p.color,
    offsetSeconds: p.offsetSeconds || 0,
    side: p.side || 0,
    platformIds: p.platformIds || [],
    source: live
      ? { kind: "taLive", playerId: String(p.playerId) }
      : { kind: "tarf", path: p.tarfPath },
    settings: legacySettings(p.settings || {}, p),
  }));
  for (const p of players)
    for (const key of ["avatarUrl", "color"])
      if (p[key] === undefined) delete p[key];
  const views = sent.map((p) => ({
    id: p.id,
    player: p.id,
    visible: p.visible !== false,
    ...(live ? { rect: [p.x, p.y, p.width, p.height] } : {}),
  }));
  const config: Record<string, unknown> = {
    players,
    views,
    showNames: message.showNames !== false,
  };
  if (message.focus !== undefined) config.focus = message.focus;
  if (message.audio !== undefined) config.audio = message.audio;
  else if (live) {
    const audible = sent.find(
      (p) => p.visible !== false && (p.masterVolume as number) > 0,
    );
    config.audio = audible?.id || null;
    if (audible)
      config.transport = {
        volume: audible.masterVolume,
        hitsoundVolume: audible.hitsoundVolume || 0,
      };
  }
  if (LAYOUTS.includes(message.layout as string))
    config.layout = message.layout;
  if (message.scores) config.scores = message.scores;
  if (message.volume !== undefined)
    config.transport = { volume: message.volume };
  if (message.hitsoundVolume !== undefined)
    config.transport = {
      ...(config.transport as object),
      hitsoundVolume: message.hitsoundVolume,
    };
  return { compositor: validateCompositor(config, base) };
}

function legacySettings(
  values: Record<string, unknown>,
  player: LegacyPlayer,
): Values {
  const settings: Values = {};
  for (const [key, value] of Object.entries(values)) {
    try {
      Object.assign(settings, validateSettings({ [key]: value }));
    } catch {}
  }
  if (player.lights)
    settings.environmentEffects =
      ({ full: "all", static: "off", none: "none" } as Record<string, string>)[
        player.lights
      ] || "all";
  if (player.backgroundColor) settings.backgroundColor = player.backgroundColor;
  if (player.hidePlatform !== undefined)
    settings.envParts = player.hidePlatform ? ["PlayersPlace"] : [];
  return settings;
}
