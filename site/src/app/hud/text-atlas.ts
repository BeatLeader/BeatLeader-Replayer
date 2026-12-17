// The overlay's single glyph atlas (crates/bsr-shell-hud atlas): HUD MSDF, effect sprites, the game's SDF as 1 - alpha.
import { noFrames } from "../page/no-frames.ts";
import { overlay_atlas_size } from "../pkg/bsr_web.js";
import { nextTask } from "../render/tasks.ts";

export interface AtlasPlayer {
  set_hud_atlas(width: number, height: number, rgba: Uint8Array): void;
}

export interface Pixels {
  width: number;
  height: number;
  data: Uint8Array;
}

class TextAtlas {
  readonly #player: AtlasPlayer;
  readonly #width: number;
  readonly #height: number;
  readonly #rgba: Uint8Array;
  #pending = false;

  constructor(player: AtlasPlayer) {
    this.#player = player;
    [this.#width, this.#height] = overlay_atlas_size();
    this.#rgba = new Uint8Array(this.#width * this.#height * 4);
  }

  put(x: number, y: number, width: number, height: number, rgba: Uint8Array) {
    for (let row = 0; row < height; row++) {
      this.#rgba.set(
        rgba.subarray(row * width * 4, (row + 1) * width * 4),
        ((y + row) * this.#width + x) * 4,
      );
    }
    if (this.#pending) return;
    this.#pending = true;
    const upload = () => {
      this.#pending = false;
      this.#player.set_hud_atlas(this.#width, this.#height, this.#rgba);
    };
    if (noFrames()) void nextTask().then(upload);
    else requestAnimationFrame(upload);
  }
}

const atlases = new WeakMap<AtlasPlayer, TextAtlas>();

export function textAtlas(player: AtlasPlayer): TextAtlas {
  let atlas = atlases.get(player);
  if (!atlas) {
    atlas = new TextAtlas(player);
    atlases.set(player, atlas);
  }
  return atlas;
}

// As stored: no color space conversion, no premultiplication.
export async function imagePixels(url: string): Promise<Pixels> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  const bitmap = await createImageBitmap(await response.blob(), {
    colorSpaceConversion: "none",
    premultiplyAlpha: "none",
  });
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(bitmap, 0, 0);
  const data = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
  return {
    width: bitmap.width,
    height: bitmap.height,
    data: new Uint8Array(data.data.buffer),
  };
}
