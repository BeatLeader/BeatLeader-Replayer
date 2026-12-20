import { DIRECTIONS, place } from "../labels.ts";
import { eventText } from "../lights/basic.ts";
import { PROP_LABEL } from "../lights/keys.ts";
import { basicName } from "../lights/lanes.ts";
import { keyText } from "../lights/track-read.ts";
import type { SoundLink } from "../sound/sounds.ts";
import type { EditorState } from "../state/state.svelte.ts";
import type { Hit, KeyHit } from "./layout.ts";

export const clock = (t: number) =>
  `${Math.floor(t / 60)}:${(t % 60).toFixed(3).padStart(6, "0")}`;

function soundLabel(s: EditorState, link: SoundLink | null): string {
  if (!s.song.linkChannels.length) return "";
  if (!link) return " · no sound within 30 ms";
  const name =
    s.song.analysis?.channels.find((c) => c.id === link.channel)?.label ??
    link.channel;
  const ms = Math.round(link.dt * 1000);
  return ` · on ${name}${ms ? ` (${ms > 0 ? "+" : ""}${ms} ms)` : ""}`;
}

export function describe(
  s: EditorState,
  h: Hit,
  noteLinks: Map<number, SoundLink>,
): string {
  const o = h.obj!;
  const at = `beat ${+o.b.toFixed(3)}`;
  switch (h.kind) {
    case "note":
      return `${o.c === 0 ? "Red" : "Blue"} note · ${at} · ${place(o.x, o.y)} · ${DIRECTIONS[o.d] ?? o.d}${o.a ? ` ${o.a}°` : ""}${soundLabel(s, noteLinks.get(o.id) ?? s.song.noteSound(o.b))}`;
    case "bomb":
      return `Bomb · ${at} · ${place(o.x, o.y)}`;
    case "wall":
      return `Wall · ${at} · ${+o.d.toFixed(3)} beats · columns ${o.x + 1}–${o.x + o.w} · row ${o.y + 1}, height ${o.h}`;
    case "arc":
      return `${o.c === 0 ? "Red" : "Blue"} arc · ${at} ${place(o.x, o.y)} ${DIRECTIONS[o.d] ?? o.d} → beat ${+o.tb.toFixed(3)} ${place(o.tx, o.ty)} ${DIRECTIONS[o.tc] ?? o.tc} · curves ${o.mu}/${o.tmu}`;
    case "chain":
      return `${o.c === 0 ? "Red" : "Blue"} chain · ${at} → ${+o.tb.toFixed(3)} · ${o.sc} links`;
    case "event":
      return `${basicName(s.environment, o.et)} · ${at} · ${eventText(s.environment, o.et, o.i, o.f ?? 1)}`;
    case "boost":
      return `Boost ${o.o ? "on" : "off"} · ${at}`;
    default:
      return `${h.kind} · ${at}`;
  }
}

export function describeKeys(h: KeyHit): string {
  if (h.keys.length === 1)
    return `${h.lane.group!.name} · ${keyText(h.keys[0], h.lane.group!)}`;
  const props = [...new Set(h.keys.map((k) => PROP_LABEL[k.prop]))];
  return `${h.lane.group!.name} · ${h.keys.length} keys at beat ${+h.keys[0].beat.toFixed(4)}: ${props.join(", ")} · ${h.keys.map((k) => keyText(k, h.lane.group!)).join(" | ")}`;
}
