// The flying score texts and the bad-cut / miss effects (crates/bsr-shell-hud's hit_scores) in one of three looks.
import { HitScoreEffects } from "../pkg/bsr_web.js";
import { fallbackGlyph, fallbackLines } from "./fallback-glyphs.ts";
import { engineConfig, type HsvConfig } from "./hsv-config.ts";
import {
  imagePixels,
  textAtlas,
  type AtlasPlayer,
  type Pixels,
} from "./text-atlas.ts";

// the longest an effect lives (song s): the game's 0.7 s real (+ two frames)
const WINDOW = 3;
const NONE = new Float32Array(0);

export interface HitScoresPlayer extends AtlasPlayer {
  hit_scores(time: number, window: number): Float32Array | undefined;
  floor_type(): number | undefined;
  set_hit_score_quads(quads: Float32Array): void;
}

interface HitScoresSettings {
  get(key: string): unknown;
}

export type LookKind = "game" | "master" | "hsv";

export interface Entry {
  kind: LookKind;
  config: HsvConfig | null;
}

export interface TextOptions {
  hsv: boolean;
  richText: boolean;
  style: number;
}

// FontStyles bold | italic
export const SCORE_TEXT: TextOptions = {
  hsv: false,
  richText: false,
  style: 3,
};
export const HSV_TEXT: TextOptions = { hsv: true, richText: true, style: 3 };

export class HitScores {
  readonly player: HitScoresPlayer;
  readonly #settings: HitScoresSettings;
  // the score JSON's validContexts (golf inverts the Classic look's colours)
  readonly #context: () => number | null | undefined;
  #entry: Entry = { kind: "master", config: null };
  #effects: HitScoreEffects | null = null;
  #loading: Promise<void> | null = null;
  #shown = false;

  constructor(
    player: HitScoresPlayer,
    settings: HitScoresSettings,
    {
      context = () => null,
    }: { gameView?: boolean; context?: () => number | null | undefined } = {},
  ) {
    this.player = player;
    this.#settings = settings;
    this.#context = context;
  }

  get entry(): Entry {
    return this.#entry;
  }

  setEntry(entry: Entry) {
    this.#entry = entry;
    if (this.#effects) this.#applyEntry(this.#effects);
  }

  get loaded(): boolean {
    return !!this.#effects;
  }

  #applyEntry(effects: HitScoreEffects) {
    const { kind, config } = this.#entry;
    if (kind === "game") effects.set_game();
    else if (config && kind === "hsv") effects.set_hsv(engineConfig(config));
    else if (config) effects.set_master(engineConfig(config));
  }

  load(): Promise<void> {
    this.#loading ??= this.#load().catch((e) => {
      console.warn("hit scores", e);
      this.#loading = null;
    });
    return this.#loading;
  }

  async #load() {
    const [fontJson, sdf, missed, bad, line]: [
      string,
      Pixels,
      Pixels,
      Pixels,
      Pixels,
    ] = await Promise.all([
      fetch("assets/hitscores/teko-medium-sdf.json").then((r) => r.text()),
      imagePixels("assets/hitscores/teko-medium-sdf.png"),
      imagePixels("assets/hitscores/missed-note.png"),
      imagePixels("assets/hitscores/bad-cut-note.png"),
      imagePixels("assets/hitscores/perfect-center-cut-line.png"),
    ]);
    const sprites = [missed, bad, line];
    const effects = new HitScoreEffects(
      fontJson,
      new Uint32Array(sprites.flatMap((s) => [s.width, s.height])),
    );
    const atlas = textAtlas(this.player);
    // TMP's SDF as 1 - alpha in rgb (the overlay's glyph shader reads 0.5 - median(rgb))
    const px = new Uint8Array(sdf.width * sdf.height * 4);
    for (let i = 0; i < sdf.width * sdf.height; i++) {
      const v = 255 - sdf.data[i * 4 + 3];
      px[i * 4] = px[i * 4 + 1] = px[i * 4 + 2] = v;
      px[i * 4 + 3] = 255;
    }
    const [fontX, fontY] = effects.font_place();
    atlas.put(fontX, fontY, sdf.width, sdf.height, px);
    const [arrowsX, arrowsY, arrowsW, arrowsH] = effects.arrows_place();
    atlas.put(arrowsX, arrowsY, arrowsW, arrowsH, effects.arrows_rgba());
    const places = effects.sprite_places();
    sprites.forEach((s, k) =>
      atlas.put(places[k * 2], places[k * 2 + 1], s.width, s.height, s.data),
    );
    effects.set_glyph_source(fallbackLines, fallbackGlyph);
    this.#putPatches(effects);
    this.#applyEntry(effects);
    this.#effects = effects;
  }

  #putPatches(effects: HitScoreEffects) {
    const patches = effects.take_patches();
    if (!patches.length) return;
    const atlas = textAtlas(this.player);
    for (const [x, y, width, height, rgba] of patches)
      atlas.put(x, y, width, height, rgba);
  }

  frame(time: number, session: boolean) {
    if (!session || !this.#settings.get("hitScores")) {
      if (this.#shown) {
        this.player.set_hit_score_quads(NONE);
        this.#shown = false;
      }
      return;
    }
    const effects = this.#effects;
    if (!effects) {
      this.load();
      return;
    }
    // the guarded player answers undefined once the device is lost
    const records = this.player.hit_scores(time, WINDOW) ?? NONE;
    const context = this.#context();
    const quads = effects.quads(
      records,
      time,
      this.player.floor_type() ?? -1,
      this.#settings.get("hitScoreItalics") === false,
      this.#settings.get("hitScoreBloom") === true,
      typeof context === "number" ? context : undefined,
    );
    this.#putPatches(effects);
    if (quads.length || this.#shown) this.player.set_hit_score_quads(quads);
    this.#shown = quads.length > 0;
  }
}
