// The public control API for a framed page: commands from the parent window (any origin) and the page itself.
import {
  validateCompositor,
  type CompositorConfig,
} from "../compositor/protocol.ts";
import { defaults, type Values } from "../settings/settings.ts";

export const EMBED_VERSION = 1;
const commands = new Set([
  "ping",
  "configure",
  "config-url",
  "load",
  "settings",
  "transport",
  "get-state",
  "go-live",
  "stop",
  "clip",
  "inspect",
]);
const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const own = (value: object, key: string) =>
  Object.prototype.hasOwnProperty.call(value, key);

export interface PreviewSourceSpec {
  key?: string;
  hash?: string;
  zip?: string;
  leaderboard?: string;
}

export type Source =
  | { kind: "tarf"; path: string; map?: string }
  | { kind: "compilation"; path: string; clip?: number; loop?: boolean }
  | { kind: "anticheat"; path: string; mark?: number }
  | { kind: "link"; link: string }
  | { kind: "files"; map: string; bsor: string }
  | { kind: "score"; scoreId: string }
  | { kind: "playlist"; playlist: string }
  | { kind: "live"; playerId: string; delay?: number }
  | { kind: "taLive"; playerId: string; socket?: string; delay?: number }
  | {
      kind: "preview";
      source: PreviewSourceSpec;
      mode?: string;
      difficulty?: string;
      replay?: "beatleader";
    };

export interface Transport {
  playing?: boolean;
  time?: number;
  rate?: number;
  volume?: number;
  hitsoundVolume?: number;
}

export interface Camera {
  mode: "free" | "pov" | "raw";
  px?: number;
  py?: number;
  pz?: number;
  rx?: number;
  ry?: number;
}

export interface View {
  zen?: boolean;
  hideUI?: boolean;
  camera?: Camera;
}

export interface ShowcaseMap {
  source: PreviewSourceSpec;
  mode?: string;
  difficulty?: string;
  replay?: "beatleader";
  start?: number;
  duration?: number;
}

export interface Showcase {
  maps: ShowcaseMap[];
  mode?: "preview" | "lightshow";
  loop?: boolean;
}

export interface Config {
  version: number;
  compositor?: CompositorConfig;
  settings?: Values;
  source?: Source | null;
  transport?: Transport;
  view?: View;
  showcase?: Showcase | null;
}

export interface EmbedActions {
  initialConfig?: Config | null;
  features?: string[];
  configure(config: Config): Promise<void> | void;
  transport(value: Transport): Promise<void> | void;
  state(): object;
  settings(playerId?: string): Values;
  playerSettings?(id: string, values: Values): Promise<void> | void;
  goLive(): void;
  stop(): void;
  // a compilation's clip by index, `time` seconds into it
  clip?(index: number, time?: number): Promise<void> | void;
  // opens or closes the Inspect tool
  inspect?(open: boolean): void;
  // the first command from the parent window
  controlled?(): void;
}

type Message = Record<string, unknown> & { type: string };

export interface Host {
  location: { href: string };
  parent: unknown;
  addEventListener(
    type: "message",
    listener: (event: MessageEvent) => void,
  ): void;
  removeEventListener(
    type: "message",
    listener: (event: MessageEvent) => void,
  ): void;
}

export function validateSettings(values: unknown): Values {
  if (!object(values)) throw new Error("settings must be an object");
  const known = defaults();
  const out: Values = {};
  for (const [key, value] of Object.entries(values)) {
    if (!own(known, key)) throw new Error(`unknown setting ${key}`);
    const base = known[key];
    if (typeof base === "boolean" && typeof value !== "boolean")
      throw new Error(`${key} must be a boolean`);
    if (
      typeof base === "number" &&
      (typeof value !== "number" || !Number.isFinite(value))
    )
      throw new Error(`${key} must be a finite number`);
    if (
      typeof base === "string" &&
      !["string", "number"].includes(typeof value)
    )
      throw new Error(`${key} must be a string or number`);
    if (Array.isArray(base) && !Array.isArray(value))
      throw new Error(`${key} must be an array`);
    if (object(base) && !object(value))
      throw new Error(`${key} must be an object`);
    // refuses cyclic values
    if (value !== null && typeof value === "object") JSON.stringify(value);
    out[key] = value;
  }
  if (
    own(out, "lightshowMode") &&
    !["full", "full-lightshow"].includes(out.lightshowMode as string)
  )
    throw new Error("lightshowMode must be full or full-lightshow");
  if (
    own(out, "fpsLimit") &&
    ((out.fpsLimit as number) < 0 || (out.fpsLimit as number) > 240)
  )
    throw new Error("fpsLimit must be 0..240");
  if (
    own(out, "pixelRatio") &&
    !(Number(out.pixelRatio) > 0 && Number(out.pixelRatio) <= 4)
  )
    throw new Error("pixelRatio must be greater than 0 and at most 4");
  return out;
}

export function validateTransport(value: unknown): Transport {
  if (!object(value)) throw new Error("transport must be an object");
  const out: Transport = {};
  for (const key of Object.keys(value))
    if (!["playing", "time", "rate", "volume", "hitsoundVolume"].includes(key))
      throw new Error(`unknown transport field ${key}`);
  if (own(value, "playing")) {
    if (typeof value.playing !== "boolean")
      throw new Error("playing must be a boolean");
    out.playing = value.playing;
  }
  for (const [key, min, max] of [
    ["time", 0, 86400],
    ["rate", 0.01, 2],
    ["volume", 0, 1],
    ["hitsoundVolume", 0, 1],
  ] as const) {
    if (!own(value, key)) continue;
    const n = value[key];
    if (typeof n !== "number" || !Number.isFinite(n) || n < min || n > max)
      throw new Error(`${key} must be ${min}..${max}`);
    out[key] = n;
  }
  return out;
}

function urlAt(value: unknown, base: string): string {
  if (typeof value !== "string" || !value.trim())
    throw new Error("source URL must be a nonempty string");
  const url = new URL(value, base);
  if (!["http:", "https:", "blob:"].includes(url.protocol))
    throw new Error("source URL must use http:, https: or blob:");
  return url.href;
}

export function validateSource(value: unknown, base: string): Source | null {
  if (value === null) return null;
  if (!object(value)) throw new Error("source must be an object or null");
  const out: Record<string, unknown> = { ...value };
  const requireText = (key: string) => {
    if (typeof out[key] !== "string" || !(out[key] as string).trim())
      throw new Error(`${out.kind}.${key} must be a nonempty string`);
  };
  switch (out.kind) {
    case "tarf":
      out.path = urlAt(out.path, base);
      if (out.map) out.map = urlAt(out.map, base);
      break;
    case "compilation":
      out.path = urlAt(out.path, base);
      if (
        out.clip !== undefined &&
        !(Number.isInteger(out.clip) && (out.clip as number) >= 0)
      )
        throw new Error("compilation.clip must be a clip index");
      if (out.loop !== undefined && typeof out.loop !== "boolean")
        throw new Error("compilation.loop must be a boolean");
      break;
    case "anticheat":
      out.path = urlAt(out.path, base);
      if (
        out.mark !== undefined &&
        !(Number.isFinite(out.mark) && (out.mark as number) >= 0)
      )
        throw new Error("anticheat.mark must be seconds into the song");
      break;
    case "link":
      out.link = urlAt(out.link, base);
      break;
    case "files":
      out.map = urlAt(out.map, base);
      out.bsor = urlAt(out.bsor, base);
      break;
    case "score":
      requireText("scoreId");
      break;
    case "playlist":
      requireText("playlist");
      break;
    case "live":
      requireText("playerId");
      break;
    case "taLive":
      requireText("playerId");
      if (out.socket) {
        const url = new URL(out.socket as string, base);
        if (!["ws:", "wss:"].includes(url.protocol))
          throw new Error("TA socket must use ws: or wss:");
        out.socket = url.href;
      }
      if (
        out.delay !== undefined &&
        !(
          Number.isFinite(out.delay) &&
          (out.delay as number) >= 0.1 &&
          (out.delay as number) <= 30
        )
      )
        throw new Error("TA delay must be 0.1..30 seconds");
      break;
    case "preview": {
      if (!object(out.source))
        throw new Error("preview.source must be an object");
      if (
        Object.keys(out.source).length !== 1 ||
        !["key", "hash", "zip", "leaderboard"].some((k) =>
          own(out.source as object, k),
        )
      )
        throw new Error(
          "preview.source needs exactly one key, hash, zip or leaderboard",
        );
      if (own(out, "replay") && out.replay !== "beatleader")
        throw new Error("preview.replay must be beatleader");
      const source: Record<string, unknown> = { ...out.source };
      for (const [key, v] of Object.entries(source))
        if (typeof v !== "string" || !v.trim())
          throw new Error(`preview.source.${key} must be a nonempty string`);
      if (source.zip) source.zip = urlAt(source.zip, base);
      out.source = source;
      break;
    }
    default:
      throw new Error(`unknown source kind ${out.kind}`);
  }
  return out as Source;
}

export function validateConfig(value: unknown, base: string): Config {
  if (!object(value)) throw new Error("configuration must be an object");
  if (value.version !== undefined && value.version !== EMBED_VERSION)
    throw new Error("unsupported configuration version");
  for (const key of Object.keys(value))
    if (
      ![
        "version",
        "settings",
        "source",
        "transport",
        "view",
        "showcase",
        "compositor",
      ].includes(key)
    )
      throw new Error(`unknown configuration field ${key}`);
  const out: Config = { version: EMBED_VERSION };
  if (own(value, "compositor"))
    out.compositor = validateCompositor(value.compositor, base);
  if (own(value, "settings")) out.settings = validateSettings(value.settings);
  if (own(value, "source")) out.source = validateSource(value.source, base);
  if (own(value, "transport"))
    out.transport = validateTransport(value.transport);
  if (own(value, "view")) {
    const view = value.view;
    if (!object(view)) throw new Error("view must be an object");
    for (const key of Object.keys(view))
      if (!["zen", "hideUI", "camera"].includes(key))
        throw new Error(`unknown view field ${key}`);
    for (const key of ["zen", "hideUI"])
      if (own(view, key) && typeof view[key] !== "boolean")
        throw new Error(`view.${key} must be a boolean`);
    out.view = { ...view } as View;
    if (own(view, "camera")) {
      const c = view.camera;
      if (!object(c) || !["free", "pov", "raw"].includes(c.mode as string))
        throw new Error("view.camera.mode must be free, pov or raw");
      for (const key of Object.keys(c))
        if (!["mode", "px", "py", "pz", "rx", "ry"].includes(key))
          throw new Error(`unknown camera field ${key}`);
      for (const key of ["px", "py", "pz", "rx", "ry"])
        if (own(c, key) && !Number.isFinite(c[key]))
          throw new Error(`camera.${key} must be finite`);
    }
  }
  if (own(value, "showcase")) {
    if (value.showcase === null) out.showcase = null;
    else {
      const showcase = value.showcase;
      if (
        !object(showcase) ||
        !Array.isArray(showcase.maps) ||
        !showcase.maps.length
      )
        throw new Error("showcase.maps must be a nonempty array");
      if (
        showcase.mode !== undefined &&
        !["preview", "lightshow"].includes(showcase.mode as string)
      )
        throw new Error("showcase.mode must be preview or lightshow");
      out.showcase = {
        ...showcase,
        maps: (showcase.maps as unknown[]).map((map) => {
          if (!object(map)) throw new Error("showcase map must be an object");
          const source = validateSource(
            {
              kind: "preview",
              source: map.source,
              mode: map.mode,
              difficulty: map.difficulty,
              ...(own(map, "replay") ? { replay: map.replay } : {}),
            },
            base,
          ) as Extract<Source, { kind: "preview" }>;
          for (const [key, min] of [
            ["start", 0],
            ["duration", 0.1],
          ] as const)
            if (
              map[key] !== undefined &&
              !(Number.isFinite(map[key]) && (map[key] as number) >= min)
            )
              throw new Error(`showcase map ${key} is invalid`);
          return { ...map, source: source.source } as ShowcaseMap;
        }),
      } as Showcase;
      if (showcase.loop !== undefined && typeof showcase.loop !== "boolean")
        throw new Error("showcase.loop must be a boolean");
    }
  }
  if (out.source && out.showcase)
    throw new Error("choose source or showcase in one configuration");
  return out;
}

export async function fetchConfig(path: string, base: string): Promise<Config> {
  const url = urlAt(path, base);
  const response = await fetch(url);
  if (!response.ok)
    throw new Error(`configuration returned HTTP ${response.status}`);
  return validateConfig(await response.json(), response.url || url);
}

let startup: Promise<Config> | null = null;

// boot.ts and the page share the page's ?config= request.
export function startupConfig(path: string, base: string): Promise<Config> {
  startup ??= fetchConfig(path, base);
  return startup;
}

const errorText = (error: unknown) =>
  String((error as Error)?.message || error);

export class EmbedControl {
  readonly actions: EmbedActions;
  readonly host: Host;
  queue: Promise<unknown>;
  readonly onMessage: (event: MessageEvent) => void;
  // whether the parent window has sent a command: the page then never shows its own start page
  controlled = false;

  constructor(actions: EmbedActions, host: Host = window as unknown as Host) {
    this.actions = actions;
    this.host = host;
    this.queue = Promise.resolve()
      .then(
        () => actions.initialConfig && actions.configure(actions.initialConfig),
      )
      .catch((error) =>
        this.emit({
          type: "replayx:error",
          error: `configuration: ${errorText(error)}`,
        }),
      );
    this.onMessage = (event) => {
      const message = event.data;
      if (
        !object(message) ||
        typeof message.type !== "string" ||
        !message.type.startsWith("replayx:")
      )
        return;
      const command = message.type.slice(8);
      if (!commands.has(command) || !this.accepts(event)) return;
      if (!this.controlled && event.source !== (this.host as unknown)) {
        this.controlled = true;
        this.actions.controlled?.();
      }
      this.queue = this.queue.then(async () => {
        try {
          if (message.version !== EMBED_VERSION)
            throw new Error("unsupported message version");
          const result = await this.command(
            command,
            message as Message,
            this.host.location.href,
          );
          this.reply(event.source, {
            type: "replayx:result",
            requestId: message.requestId ?? null,
            command,
            ok: true,
            state: this.actions.state(),
            ...result,
          });
        } catch (error) {
          this.reply(event.source, {
            type: "replayx:result",
            requestId: message.requestId ?? null,
            command,
            ok: false,
            error: errorText(error),
          });
        }
      });
    };
    host.addEventListener("message", this.onMessage);
    this.queue.then(() => this.ready());
  }

  accepts(event: MessageEvent): boolean {
    return (
      event.source === (this.host as unknown) ||
      (this.host.parent !== this.host && event.source === this.host.parent)
    );
  }

  reply(target: unknown, message: Message) {
    if (target) {
      try {
        (target as Window).postMessage(
          { version: EMBED_VERSION, ...message },
          "*",
        );
      } catch {}
    }
  }

  emit(message: Message) {
    if (this.host.parent !== this.host) this.reply(this.host.parent, message);
  }

  ready() {
    this.emit({
      type: "replayx:ready",
      commands: [...commands],
      settings: defaults(),
      features: this.actions.features || [],
    });
  }

  async configUrl(
    path: unknown,
    base = this.host.location.href,
  ): Promise<Config> {
    const config = await fetchConfig(path as string, base);
    await this.actions.configure(config);
    return config;
  }

  async command(
    command: string,
    message: Message,
    base: string,
  ): Promise<Record<string, unknown> | undefined> {
    if (command === "ping") this.ready();
    else if (command === "configure")
      await this.actions.configure(validateConfig(message.config, base));
    else if (command === "config-url") await this.configUrl(message.url, base);
    else if (command === "load")
      await this.actions.configure(
        validateConfig({ source: message.source }, base),
      );
    else if (command === "settings") {
      if (own(message, "playerId")) {
        this.requirePlayer(message.playerId);
        await this.actions.playerSettings!(
          message.playerId as string,
          validateSettings(message.settings),
        );
      } else
        await this.actions.configure(
          validateConfig({ settings: message.settings }, base),
        );
    } else if (command === "transport")
      await this.actions.transport(validateTransport(message.transport));
    else if (command === "go-live") this.actions.goLive();
    else if (command === "stop") this.actions.stop();
    else if (command === "clip") {
      if (!this.actions.clip)
        throw new Error("clip is only supported by the single viewer");
      if (!Number.isInteger(message.index) || (message.index as number) < 0)
        throw new Error("index must be a clip index");
      if (
        own(message, "time") &&
        !(Number.isFinite(message.time) && (message.time as number) >= 0)
      )
        throw new Error("time must be seconds into the clip");
      await this.actions.clip(
        message.index as number,
        message.time as number | undefined,
      );
    }
    if (command === "inspect") {
      if (!this.actions.inspect)
        throw new Error("inspect is only supported by the single viewer");
      if (own(message, "open") && typeof message.open !== "boolean")
        throw new Error("open must be a boolean");
      this.actions.inspect(message.open !== false);
    }
    if (command === "get-state") {
      if (own(message, "playerId")) this.requirePlayer(message.playerId);
      return {
        settings: this.actions.settings(message.playerId as string | undefined),
        ...(own(message, "playerId") ? { playerId: message.playerId } : {}),
      };
    }
  }

  requirePlayer(id: unknown) {
    if (typeof id !== "string" || !id.trim() || id.length > 128)
      throw new Error(
        "playerId must be a nonempty compositor player ID, at most 128 characters",
      );
    if (!this.actions.playerSettings)
      throw new Error("playerId is only supported by the compositor");
  }

  dispose() {
    this.host.removeEventListener("message", this.onMessage);
  }
}
