// The in-world HUD. The gameplay HUD is crates/bsr-shell-hud's hud in the engine package (HudTexts): world-space quads
// the engine's overlay draws depth-tested against the scene (Teko-Bold MSDF glyphs laid out as A-Frame's text does, the
// multiplier ring, the energy bar, the RESTART SONG panel). The loading screen's texts stay DOM canvases
// (islands/stage/HudLayer.svelte) placed by a CSS matrix3d onto their world plane; the RESTART SONG panel keeps such a
// canvas, transparent, as its click target. Positions: Unity space.
import {mount} from 'svelte';
import HudLayer from '../islands/stage/HudLayer.svelte';
import {HudCanvas} from '../islands/stage/hud-layer.svelte.ts';
import {HudTexts, msdf_alpha} from './pkg/bsr_web.js';
import {textAtlas, type AtlasPlayer} from './text-atlas.ts';

type Vec3 = [number, number, number];
// a plane rectangle [u0, v0, u1, v1] in plane units (v up)
type Bounds = [number, number, number, number];

const NONE = new Float32Array(0);
const TEXT_COLOR = '#FAFAFA';
// a DOM item with a corner this close to the camera plane (m) is hidden
const NEAR = 0.05;
// the menu's texts and the restart button's hit area
const LOADING = {position: [0, 1.7, 0.999] as Vec3, width: 0.65, wrapCount: 16, letterSpacing: 1};
const GESTURE = {position: [0, 1.68081, 0.99] as Vec3, width: 1, wrapCount: 15, letterSpacing: 1, text: 'CLICK ANYWHERE TO PLAY'};
const BUTTON = {position: [0, 1.1, 2] as Vec3, unit: 0.0025, bounds: [-200, -54, 200, 54] as Bounds};

export interface HudPlayer extends AtlasPlayer {
	score_hud(): Float32Array | undefined;
	camera_state(): Float32Array | undefined;
	set_hud(quads: Float32Array): void;
}

interface HudSettings {
	settings: {showHud?: unknown; showFps?: unknown; lightshowMode?: unknown};
}

// `preview`: no score HUD nor replay FPS
export interface HudUi {
	session?: boolean;
	preview?: boolean;
	paused?: boolean;
	finished?: boolean;
	gesture?: boolean;
	loadingText?: string;
	fps?: number;
	replayFps?: number;
}

// A canvas on a world plane facing the menu: painted by `draw(ctx, k)` at k canvas px per plane unit.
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

// A text in the HUD font's white-with-alpha atlas (HudTexts.dom_text's layout).
class DomText extends DomItem {
	readonly #texts: HudTexts;
	readonly #atlas: HTMLCanvasElement;
	readonly #options: {width: number; wrapCount: number; letterSpacing: number};
	#text: string | null = null;
	// per glyph: atlas x, y, quad u, v, w, h
	#glyphs: Float64Array = new Float64Array(0);

	constructor(texts: HudTexts, atlas: HTMLCanvasElement, options: {position: Vec3; width: number; wrapCount: number; letterSpacing: number}) {
		super(options.position, 1, [0, 0, 1, 1]);
		this.#texts = texts;
		this.#atlas = atlas;
		this.#options = options;
	}

	setText(text: string) {
		if (text === this.#text) return;
		this.#text = text;
		const {width, wrapCount, letterSpacing} = this.#options;
		const layout = this.#texts.dom_text(text, width, wrapCount, letterSpacing);
		this.unit = layout[0];
		this.bounds = [layout[1], layout[2], layout[3], layout[4]];
		this.#glyphs = layout.subarray(5);
		this.dirty = true;
		this.placed = false;
	}

	draw(ctx: CanvasRenderingContext2D, k: number) {
		const [u0, , , v1] = this.bounds;
		const g = this.#glyphs;
		ctx.imageSmoothingEnabled = true;
		ctx.imageSmoothingQuality = 'high';
		for (let i = 0; i < g.length; i += 6) {
			const [x, y, u, v, w, h] = [g[i], g[i + 1], g[i + 2], g[i + 3], g[i + 4], g[i + 5]];
			ctx.drawImage(this.#atlas, x, y, w, h, (u - u0) * k, (v1 - v) * k, w * k, h * k);
		}
		ctx.globalCompositeOperation = 'source-in';
		ctx.fillStyle = TEXT_COLOR;
		ctx.fillRect(0, 0, ctx.canvas.width, ctx.canvas.height);
		ctx.globalCompositeOperation = 'source-over';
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

// by the unit quaternion (x, y, z, w)
function rotate(x: number, y: number, z: number, w: number, v: Vec3): Vec3 {
	const tx = 2 * (y * v[2] - z * v[1]);
	const ty = 2 * (z * v[0] - x * v[2]);
	const tz = 2 * (x * v[1] - y * v[0]);
	return [v[0] + w * tx + (y * tz - z * ty), v[1] + w * ty + (z * tx - x * tz), v[2] + w * tz + (x * ty - y * tx)];
}

export class Hud {
	// resolves once the font is in (the HUD shows from then on)
	readonly load: Promise<void>;
	// the RESTART SONG panel's click
	restart: (() => void) | null = null;
	readonly #player: HudPlayer;
	readonly #settings: HudSettings;
	readonly #headless: boolean;
	#texts: HudTexts | null = null;
	#dom: DomItems | null = null;
	// kept by a ResizeObserver so the placement reads no layout per frame
	#stageSize: [number, number] = [window.innerWidth, window.innerHeight];
	#placedFor = '';

	constructor(player: HudPlayer, settings: HudSettings, {headless = false}: {headless?: boolean} = {}) {
		this.#player = player;
		this.#settings = settings;
		this.#headless = headless;
		const stage = document.getElementById('stage');
		if (!headless && stage && window.ResizeObserver) new ResizeObserver(() => (this.#stageSize = [stage.clientWidth || 1, stage.clientHeight || 1])).observe(stage);
		this.load = this.#loadFont();
	}

	// the font is in
	get ready(): boolean {
		return !!this.#texts;
	}

	async #loadFont() {
		const [json, image] = await Promise.all([fetch('assets/fonts/Teko-Bold.json').then(r => r.text()), loadImage('assets/fonts/Teko-Bold.png')]);
		const texts = new HudTexts(json);
		const canvas = document.createElement('canvas');
		canvas.width = image.width;
		canvas.height = image.height;
		const ctx = canvas.getContext('2d', {willReadFrequently: true})!;
		ctx.drawImage(image, 0, 0);
		const data = ctx.getImageData(0, 0, image.width, image.height);
		// the raw RGBA at the shared atlas's top-left for the engine's glyph shader
		textAtlas(this.#player).put(0, 0, image.width, image.height, new Uint8Array(data.data));
		this.#texts = texts;
		if (this.#headless) return;
		// the DOM texts': white with the MSDF alpha (A-Frame's msdf shader, negate: true; at the atlas resolution fwidth is
		// one texel), in place
		msdf_alpha(new Uint8Array(data.data.buffer, data.data.byteOffset, data.data.byteLength));
		ctx.putImageData(data, 0, 0);
		const gesture = new DomText(texts, canvas, GESTURE);
		gesture.setText(GESTURE.text);
		const dom: DomItems = {button: new DomItem(BUTTON.position, BUTTON.unit, BUTTON.bounds), loading: new DomText(texts, canvas, LOADING), gesture};
		const layer = document.getElementById('hudLayer');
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

	// Per frame after Player.frame.
	update(ui: HudUi) {
		const texts = this.#texts;
		if (!texts) return;
		const s = this.#settings.settings;
		const lightshowOnly = s.lightshowMode === 'full-lightshow';
		// the guarded player answers undefined once the device is lost
		const score = ui.session && !ui.preview ? (this.#player.score_hud() ?? NONE) : NONE;
		const camera = this.#player.camera_state() ?? NONE;
		const quads = texts.update(!!ui.session, !!ui.preview, !!ui.paused, !!ui.finished, ui.fps || 0, ui.replayFps || 0, !!s.showHud, !!s.showFps, lightshowOnly, score, camera, performance.now());
		if (quads) this.#player.set_hud(quads);
		const dom = this.#dom;
		if (!dom) return;
		dom.button.show(texts.button_visible());
		dom.loading.show(!lightshowOnly && !!ui.loadingText);
		if (ui.loadingText) dom.loading.setText(ui.loadingText);
		dom.gesture.show(!lightshowOnly && !!ui.gesture);
		this.#place(dom, camera);
	}

	// Places the visible DOM items: a canvas re-renders when its content or on-screen scale changed; transforms are
	// written only when the camera, the viewport or an item changed.
	#place(dom: DomItems, cam: Float32Array) {
		if (cam.length < 8) return;
		const [W, H] = this.#stageSize;
		const dpr = window.devicePixelRatio || 1;
		const key = `${cam.join(',')},${W},${H}`;
		const moved = key !== this.#placedFor;
		this.#placedFor = key;
		const [cx, cy, cz, qx, qy, qz, qw, fov] = cam;
		const f = 1 / Math.tan((fov * Math.PI) / 360);
		const aspect = W / H;
		// the inverse camera rotation
		const inv = (v: Vec3) => rotate(-qx, -qy, -qz, qw, v);
		for (const item of [dom.button, dom.loading, dom.gesture]) {
			const c = item.view.canvas;
			if (!item.view.visible || !c) continue;
			if (!moved && !item.dirty && item.placed) continue;
			const anchor = item.position;
			const vA = inv([anchor[0] - cx, anchor[1] - cy, anchor[2] - cz]);
			if (vA[2] < NEAR) {
				c.style.transform = 'scale(0)';
				item.placed = true;
				continue;
			}
			// canvas px per plane unit at the anchor's depth, quantized (quarter octaves) so small moves keep the canvas
			const ppm = ((f * H) / 2 / vA[2]) * dpr;
			const k = Math.pow(2, Math.round(Math.log2(Math.max(1e-4, ppm * item.unit)) * 4) / 4);
			const [u0, v0, u1, v1] = item.bounds;
			if (item.dirty || k !== item.k) {
				const w = Math.max(1, Math.ceil((u1 - u0) * k));
				const h = Math.max(1, Math.ceil((v1 - v0) * k));
				if (c.width !== w || c.height !== h) {
					c.width = w;
					c.height = h;
					c.style.width = `${w / dpr}px`;
					c.style.height = `${h / dpr}px`;
				} else {
					c.getContext('2d')!.clearRect(0, 0, w, h);
				}
				item.draw(c.getContext('2d')!, k);
				item.k = k;
				item.dirty = false;
			}
			// element px (x right, y down) -> world: origin at the plane rect's top-left, `a` metres per CSS px; the plane's
			// right is +x, its up +y
			const a = (item.unit * dpr) / k;
			const vO = inv([anchor[0] + u0 * item.unit - cx, anchor[1] + v1 * item.unit - cy, anchor[2] - cz]);
			const vX = inv([a, 0, 0]);
			const vY = inv([0, -a, 0]);
			// every corner in front of the near plane
			const w0 = vO[2];
			const wx = vX[2] * (c.width / dpr);
			const wy = vY[2] * (c.height / dpr);
			if (Math.min(w0, w0 + wx, w0 + wy, w0 + wx + wy) < NEAR) {
				c.style.transform = 'scale(0)';
				item.placed = true;
				continue;
			}
			// clip -> CSS px: X = (f / aspect · W / 2) x + W / 2 · z, Y = -(f · H / 2) y + H / 2 · z, W = z
			const kx = (f / aspect) * W * 0.5;
			const ky = f * H * 0.5;
			const col = (v: Vec3) => [kx * v[0] + W * 0.5 * v[2], -ky * v[1] + H * 0.5 * v[2], 0, v[2]];
			c.style.transform = `matrix3d(${col(vX).join(',')},${col(vY).join(',')},0,0,1,0,${col(vO).join(',')})`;
			item.placed = true;
		}
	}
}
