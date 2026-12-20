import ICONS from "../../../../shared/icons.json" with { type: "json" };
import type { ChannelId } from "../../editor/analysis/types.ts";
import { SOUND_ICONS } from "../../editor/sound/sounds.ts";
import { textAtlas, type AtlasPlayer } from "../hud/text-atlas.ts";

// free in the HUD atlas: its font from (0, 0), score sprites from (512, 0) to y 272, Teko-Medium from (0, 512)
const ORIGIN = [512, 288];
const CELL = 40;
const PITCH = 44;
const ORDER = Object.keys(SOUND_ICONS) as ChannelId[];

const placed = new WeakSet<AtlasPlayer>();

async function rasterize(markup: string): Promise<Uint8Array> {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="${CELL}" height="${CELL}">${markup.replaceAll("currentColor", "#fff")}</svg>`;
  const image = new Image(CELL, CELL);
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = CELL;
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(image, 0, 0, CELL, CELL);
  return new Uint8Array(ctx.getImageData(0, 0, CELL, CELL).data.buffer);
}

function place(player: AtlasPlayer) {
  if (placed.has(player)) return;
  placed.add(player);
  const atlas = textAtlas(player);
  const icons = ICONS as Record<string, string>;
  ORDER.forEach((id, k) => {
    void rasterize(icons[SOUND_ICONS[id]])
      .then((rgba) =>
        atlas.put(ORIGIN[0] + k * PITCH, ORIGIN[1], CELL, CELL, rgba),
      )
      .catch((e) => console.warn("sound icon", id, e));
  });
}

// [x, y, width, height] atlas pixels per channel
export function iconRects(player: unknown, ids: ChannelId[]): Float32Array {
  place(player as AtlasPlayer);
  return new Float32Array(
    ids.flatMap((id) => {
      const k = ORDER.indexOf(id);
      return k < 0
        ? [0, 0, 0, 0]
        : [ORIGIN[0] + k * PITCH, ORIGIN[1], CELL, CELL];
    }),
  );
}
