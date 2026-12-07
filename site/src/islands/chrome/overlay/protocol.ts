// The overlay mode's postMessage protocol with its host page (docs/postmessage_protocol.md, web/overlay-host.js).
import type { Summary } from "../details/info-types.ts";
import type { OverlayMode } from "../view.svelte.ts";

export const PROTOCOL = "bsr-overlay";
export const VERSION = 1;
export const ALLOWED_ORIGIN =
  /^(https:\/\/([a-z0-9-]+\.)*beatleader\.(com|xyz|net)|https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(:\d+)?)$/;
export const CAPABILITIES = [
  "open",
  "collapse",
  "expand",
  "close",
  "regions",
  "navigate",
  "remember",
  "resize",
];

export interface HostOpen {
  type: "open";
  scoreId?: string;
  link?: string;
  // with scoreId / link: that entry
  playlist?: string;
  // a player id; entering or leaving a live view reloads the page
  live?: string;
  preview?: { id?: string; hash?: string; difficulty?: string; mode?: string };
  // ms
  time?: number;
  // without it a shown player keeps its mode, a closed one opens in the viewer's last
  mode?: string;
}

type HostMessage =
  | HostOpen
  | { type: "collapse" }
  | { type: "expand" }
  // pause and hide everything, answered with 'closed'
  | { type: "close" }
  // answered with 'ready' again (a host listening late)
  | { type: "ping" }
  // 'glass': the host blurs its page under the regions that ask for it
  | { type: "host"; capabilities: string[] };

// The host draws `backdrop-filter: blur(<blur>px) saturate(<saturate>)` under the region and the player turns its own
// blur off. While the region's element enters or leaves, its glass carries the element's opacity and box this frame.
export interface Glass {
  blur: number;
  saturate: number;
  opacity?: number;
  box?: { x: number; y: number; w: number; h: number };
}

// CSS px, r: the corner radius
export interface Region {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  r: number;
  glass?: Glass;
}

interface ScoreSource {
  scoreId: string | null;
  link: string | null;
  playlistId: string | null;
}

export type PlayerMessage =
  // `mode`: what an `open` without one shows
  | { type: "ready"; capabilities: string[]; mode: OverlayMode }
  // 'expanded': one region, the whole viewport; 'closed': none
  | {
      type: "layout";
      mode: OverlayMode;
      regions: Region[];
      viewport: { w: number; h: number };
    }
  | { type: "score"; source: ScoreSource | null; info: Summary }
  // a BeatLeader website link was clicked: the host routes it
  | { type: "navigate"; url: string }
  // the bar's close button: the host decides
  | { type: "closeRequest" }
  | { type: "closed" };

export function isHostMessage(data: unknown): data is HostMessage {
  const message = data as {
    protocol?: unknown;
    version?: unknown;
    type?: unknown;
  } | null;
  return (
    !!message &&
    message.protocol === PROTOCOL &&
    message.version === VERSION &&
    typeof message.type === "string"
  );
}
