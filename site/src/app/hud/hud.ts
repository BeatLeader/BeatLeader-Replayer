// The in-world HUD (crates/bsr-shell-hud's hud): world-space quads drawn depth-tested against the scene.
import { mount } from "svelte";
import HudLayer from "../../islands/stage/HudLayer.svelte";
import { HudCanvas } from "../../islands/stage/hud-layer.svelte.ts";
import { HudTexts, msdf_alpha } from "../pkg/bsr_web.js";
import { textAtlas, type AtlasPlayer } from "./text-atlas.ts";

type Vec3 = [number, number, number];
type Bounds = [number, number, number, number];

const NONE = new Float32Array(0);
const TEXT_COLOR = "#FAFAFA";
const NEAR = 0.05;
const LOADING = {
  position: [0, 1.7, 0.999] as Vec3,
  width: 0.65,
  wrapCount: 16,
  letterSpacing: 1,
};
const GESTURE = {
  position: [0, 1.68081, 0.99] as Vec3,
  width: 1,
  wrapCount: 15,
  letterSpacing: 1,
  text: "CLICK ANYWHERE TO PLAY",
};
const BUTTON = {
  position: [0, 1.1, 2] as Vec3,
  unit: 0.0025,
  bounds: [-200, -54, 200, 54] as Bounds,
};

export interface HudPlayer extends AtlasPlayer {
  score_hud(): Float32Array | undefined;
  camera_state(): Float32Array | undefined;
  set_hud(quads: Float32Array): void;
}

interface HudSettings {
  settings: { showHud?: unknown; showFps?: unknown; lightshowMode?: unknown };
}

export interface HudUi {
  session?: boolean;
  preview?: boolean;
  paused?: boolean;
  finished?: boolean;
  gesture?: boolean;
  loadingText?: string;
  fps?: number;
  replayFps?: number;
  // a video render's clock (ms); else the page's
  now?: number;
}

class DomItem {
  readonly view = new HudCanvas();
  readonly position: Vec3;
  unit: number;
  bounds: Bounds;
  k = 0;
  dirty = true;
  placed = false;

  constructor(position: Vec3, unit: number, bounds: Bounds) {
    this.position = position;
    this.unit = unit;
    this.bounds = bounds;
  }

  show(on: boolean) {
    if (on === this.view.visible) return;
    this.view.visible = on;
    this.dirty = true;
  }

  draw(_ctx: CanvasRenderingContext2D, _k: number) {}
}

class DomText extends DomItem {
  readonly #texts: HudTexts;
  readonly #atlas: HTMLCanvasElement;
  readonly #options: {
    width: number;
    wrapCount: number;
    letterSpacing: number;
  };
  #text: string | null = null;
  #glyphs: Float64Array = new Float64Array(0);

  constructor(
    texts: HudTexts,
    atlas: HTMLCanvasElement,
    options: {
      position: Vec3;
      width: number;
      wrapCount: number;
      letterSpacing: number;
    },
  ) {
    super(options.position, 1, [0, 0, 1, 1]);
    this.#texts = texts;
    this.#atlas = atlas;
    this.#options = options;
  }

  setText(text: string) {
    if (text === this.#text) return;
    this.#text = text;
    const { width, wrapCount, letterSpacing } = this.#options;
    const layout = this.#texts.dom_text(text, width, wrapCount, letterSpacing);
    this.unit = layout[0];
    this.bounds = [layout[1], layout[2], layout[3], layout[4]];
    this.#glyphs = layout.subarray(5);
    this.dirty = true;
    this.placed = false;
  }

  draw(ctx: CanvasRenderingContext2D, k: number) {
    const [u0, , , v1] = this.bounds;
    const glyphs = this.#glyphs;
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    for (let i = 0; i < glyphs.length; i += 6) {
      const [x, y, u, v, w, h] = [
        glyphs[i],
        glyphs[i + 1],
        glyphs[i + 2],
        glyphs[i + 3],
        glyphs[i + 4],
        glyphs[i + 5],
      ];
      ctx.drawImage(
        this.#atlas,
        x,
        y,
        w,
        h,
        (u - u0) * k,
        (v1 - v) * k,
        w * k,
        h * k,
      );
    }
    ctx.globalCompositeOperation = "source-in";
    ctx.fillStyle = TEXT_COLOR;
    ctx.fillRect(0, 0, ctx.canvas.width, ctx.canvas.height);
    ctx.globalCompositeOperation = "source-over";
  }
}

interface DomItems {
  button: DomItem;
  loading: DomText;
  gesture: DomText;
}

function loadImage(url: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = url;
  });
}

function rotate(x: number, y: number, z: number, w: number, v: Vec3): Vec3 {
  const tx = 2 * (y * v[2] - z * v[1]);
  const ty = 2 * (z * v[0] - x * v[2]);
  const tz = 2 * (x * v[1] - y * v[0]);
  return [
    v[0] + w * tx + (y * tz - z * ty),
    v[1] + w * ty + (z * tx - x * tz),
    v[2] + w * tz + (x * ty - y * tx),
  ];
}

export class Hud {
  readonly load: Promise<void>;
  restart: (() => void) | null = null;
  readonly #player: HudPlayer;
  readonly #settings: HudSettings;
  readonly #headless: boolean;
  #texts: HudTexts | null = null;
  #dom: DomItems | null = null;
  // kept by a ResizeObserver so the placement reads no layout per frame
  #stageSize: [number, number] = [window.innerWidth, window.innerHeight];
  #placedFor = "";

  constructor(
    player: HudPlayer,
    settings: HudSettings,
    { headless = false }: { headless?: boolean } = {},
  ) {
    this.#player = player;
    this.#settings = settings;
    this.#headless = headless;
    const stage = document.getElementById("stage");
    if (!headless && stage && window.ResizeObserver)
      new ResizeObserver(
        () =>
          (this.#stageSize = [stage.clientWidth || 1, stage.clientHeight || 1]),
      ).observe(stage);
    this.load = this.#loadFont();
  }

  get ready(): boolean {
    return !!this.#texts;
  }

  async #loadFont() {
    const [json, image] = await Promise.all([
      fetch("assets/fonts/Teko-Bold.json").then((r) => r.text()),
      loadImage("assets/fonts/Teko-Bold.png"),
    ]);
    const texts = new HudTexts(json);
    const canvas = document.createElement("canvas");
    canvas.width = image.width;
    canvas.height = image.height;
    const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
    ctx.drawImage(image, 0, 0);
    const data = ctx.getImageData(0, 0, image.width, image.height);
    textAtlas(this.#player).put(
      0,
      0,
      image.width,
      image.height,
      new Uint8Array(data.data),
    );
    this.#texts = texts;
    if (this.#headless) return;
    // white with the MSDF alpha (A-Frame's msdf shader, negate: true; at the atlas resolution fwidth is one texel)
    msdf_alpha(
      new Uint8Array(
        data.data.buffer,
        data.data.byteOffset,
        data.data.byteLength,
      ),
    );
    ctx.putImageData(data, 0, 0);
    const gesture = new DomText(texts, canvas, GESTURE);
    gesture.setText(GESTURE.text);
    const dom: DomItems = {
      button: new DomItem(BUTTON.position, BUTTON.unit, BUTTON.bounds),
      loading: new DomText(texts, canvas, LOADING),
      gesture,
    };
    const layer = document.getElementById("hudLayer");
    if (layer) {
      mount(HudLayer, {
        target: layer,
        props: {
          button: dom.button.view,
          loading: dom.loading.view,
          gesture: dom.gesture.view,
          onRestart: () => this.restart?.(),
          onHover: (on: boolean) => texts.set_button_hover(on),
        },
      });
    }
    this.#dom = dom;
  }

  update(ui: HudUi) {
    const texts = this.#texts;
    if (!texts) return;
    const values = this.#settings.settings;
    const lightshowOnly = values.lightshowMode === "full-lightshow";
    // the guarded player answers undefined once the device is lost
    const score =
      ui.session && !ui.preview ? (this.#player.score_hud() ?? NONE) : NONE;
    const camera = this.#player.camera_state() ?? NONE;
    const quads = texts.update(
      !!ui.session,
      !!ui.preview,
      !!ui.paused,
      !!ui.finished,
      ui.fps || 0,
      ui.replayFps || 0,
      !!values.showHud,
      !!values.showFps,
      lightshowOnly,
      score,
      camera,
      ui.now ?? performance.now(),
    );
    if (quads) this.#player.set_hud(quads);
    const dom = this.#dom;
    if (!dom) return;
    dom.button.show(texts.button_visible());
    dom.loading.show(!lightshowOnly && !!ui.loadingText);
    if (ui.loadingText) dom.loading.setText(ui.loadingText);
    dom.gesture.show(!lightshowOnly && !!ui.gesture);
    this.#place(dom, camera);
  }

  #place(dom: DomItems, cam: Float32Array) {
    if (cam.length < 8) return;
    const [W, H] = this.#stageSize;
    const dpr = window.devicePixelRatio || 1;
    const key = `${cam.join(",")},${W},${H}`;
    const moved = key !== this.#placedFor;
    this.#placedFor = key;
    const [cx, cy, cz, qx, qy, qz, qw, fov] = cam;
    const f = 1 / Math.tan((fov * Math.PI) / 360);
    const aspect = W / H;
    const inv = (v: Vec3) => rotate(-qx, -qy, -qz, qw, v);
    for (const item of [dom.button, dom.loading, dom.gesture]) {
      const canvas = item.view.canvas;
      if (!item.view.visible || !canvas) continue;
      if (!moved && !item.dirty && item.placed) continue;
      const anchor = item.position;
      const vA = inv([anchor[0] - cx, anchor[1] - cy, anchor[2] - cz]);
      if (vA[2] < NEAR) {
        canvas.style.transform = "scale(0)";
        item.placed = true;
        continue;
      }
      const ppm = ((f * H) / 2 / vA[2]) * dpr;
      const k = Math.pow(
        2,
        Math.round(Math.log2(Math.max(1e-4, ppm * item.unit)) * 4) / 4,
      );
      const [u0, v0, u1, v1] = item.bounds;
      if (item.dirty || k !== item.k) {
        const w = Math.max(1, Math.ceil((u1 - u0) * k));
        const h = Math.max(1, Math.ceil((v1 - v0) * k));
        if (canvas.width !== w || canvas.height !== h) {
          canvas.width = w;
          canvas.height = h;
          canvas.style.width = `${w / dpr}px`;
          canvas.style.height = `${h / dpr}px`;
        } else {
          canvas.getContext("2d")!.clearRect(0, 0, w, h);
        }
        item.draw(canvas.getContext("2d")!, k);
        item.k = k;
        item.dirty = false;
      }
      // element px (x right, y down) -> world: origin at the plane rect's top-left, `a` metres per CSS px; the plane's
      // right is +x, its up +y
      const a = (item.unit * dpr) / k;
      const vO = inv([
        anchor[0] + u0 * item.unit - cx,
        anchor[1] + v1 * item.unit - cy,
        anchor[2] - cz,
      ]);
      const vX = inv([a, 0, 0]);
      const vY = inv([0, -a, 0]);
      const w0 = vO[2];
      const wx = vX[2] * (canvas.width / dpr);
      const wy = vY[2] * (canvas.height / dpr);
      if (Math.min(w0, w0 + wx, w0 + wy, w0 + wx + wy) < NEAR) {
        canvas.style.transform = "scale(0)";
        item.placed = true;
        continue;
      }
      // clip -> CSS px: X = (f / aspect · W / 2) x + W / 2 · z, Y = -(f · H / 2) y + H / 2 · z, W = z
      const kx = (f / aspect) * W * 0.5;
      const ky = f * H * 0.5;
      const col = (v: Vec3) => [
        kx * v[0] + W * 0.5 * v[2],
        -ky * v[1] + H * 0.5 * v[2],
        0,
        v[2],
      ];
      canvas.style.transform = `matrix3d(${col(vX).join(",")},${col(vY).join(",")},0,0,1,0,${col(vO).join(",")})`;
      item.placed = true;
    }
  }
}
