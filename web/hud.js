// The JS player's in-world HUD. The gameplay HUD is drawn by the engine's overlay as world-space quads depth-tested
// against the scene (Teko-Bold MSDF glyphs laid out as A-Frame's text does, the ring / bar / panel as shapes). The
// loading screen's texts stay DOM canvases placed by a CSS matrix3d onto their world plane; the RESTART SONG panel keeps
// such a canvas, transparent, as its click target.
// Positions are the JS player's (three.js) with z negated: Unity space.

import {msdf_alpha} from './pkg/bsr_web.js';
import {ATLAS_H, ATLAS_W, textAtlas} from './text-atlas.js';

const WRAP = 40;

// A-Frame text: textScale = width / ((0.5 + wrapCount) · font.widthFactor) metres per font unit.
function textScale(width, wrapCount, widthFactor) {
	return width / ((0.5 + wrapCount) * widthFactor);
}

// '#rrggbb' -> [r, g, b] 0..1 (sRGB: the overlay linearizes)
function rgb(hex) {
	const s = hex.replace('#', '');
	const n = s.length === 3 ? s.split('').map(c => c + c).join('') : s;
	return [0, 2, 4].map(i => parseInt(n.slice(i, i + 2), 16) / 255);
}

// The JS score texts' fade-in: 250 ms delay, 750 ms easeInOutCubic.
function fadeIn(ms) {
	const t = Math.max(0, Math.min(1, (ms - 250) / 750));
	return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
}

// Rotation about Y by `deg`: the HUD follows the 90 / 360 lane rotation.
function yawRotation(deg) {
	const yaw = (deg * Math.PI) / 180;
	return v => [v[0] * Math.cos(yaw) + v[2] * Math.sin(yaw), v[1], -v[0] * Math.sin(yaw) + v[2] * Math.cos(yaw)];
}

// Keeps the raw RGBA for the engine's glyph shader and an alpha canvas for the DOM texts (A-Frame's msdf shader,
// negate: true; at the atlas resolution fwidth is one texel).
class MsdfFont {
	constructor(json, image) {
		this.json = json;
		this.glyphs = new Map(json.chars.map(c => [c.id, c]));
		this.kern = new Map((json.kernings || []).map(k => [k.first * 65536 + k.second, k.amount]));
		const digits = json.chars.filter(c => c.id >= 48 && c.id <= 57);
		this.widthFactor = digits.reduce((s, c) => s + c.xadvance, 0) / digits.length;
		this.lineHeight = json.common.lineHeight;
		this.base = json.common.base;
		const w = image.width;
		const h = image.height;
		this.scaleW = json.common.scaleW || w;
		this.scaleH = json.common.scaleH || h;
		const canvas = document.createElement('canvas');
		canvas.width = w;
		canvas.height = h;
		const ctx = canvas.getContext('2d', {willReadFrequently: true});
		ctx.drawImage(image, 0, 0);
		const data = ctx.getImageData(0, 0, w, h);
		this.rgba = {width: w, height: h, data: new Uint8Array(data.data)};
		// white with the shader's alpha, in place
		msdf_alpha(new Uint8Array(data.data.buffer, data.data.byteOffset, data.data.byteLength));
		ctx.putImageData(data, 0, 0);
		this.atlas = canvas;
	}

	// layout-bmfont-text TextLayout.update (no wrapping) with A-Frame's centre anchoring: glyph quads in font units on
	// the text plane (u right, v up).
	layout(text, {letterSpacing = 0, lineHeight = this.lineHeight, wrapWidth = 0} = {}) {
		const lines = text.split('\n').map(line => {
			let pen = 0;
			let width = 0;
			let last = null;
			const items = [];
			for (const ch of line) {
				const g = this.glyphs.get(ch.codePointAt(0));
				if (!g) continue;
				if (last) pen += this.kern.get(last.id * 65536 + g.id) || 0;
				items.push({g, x: pen});
				width = pen + g.width + g.xoffset;
				pen += g.xadvance + letterSpacing;
				last = g;
			}
			return {items, width};
		});
		const maxWidth = Math.max(wrapWidth, ...lines.map(l => l.width));
		const descender = lineHeight - this.base;
		const height = lineHeight * lines.length - descender;
		const quads = [];
		lines.forEach((line, i) => {
			const shift = (maxWidth - line.width) / 2;
			// This font's yoffsets are baseline-relative, so its texts sit higher than their anchors, as in the JS player.
			for (const {g, x} of line.items) {
				const u = -maxWidth / 2 + shift + x + g.xoffset;
				const v = height / 2 - i * lineHeight - g.yoffset;
				quads.push({g, u, v, w: g.width, h: g.height});
			}
		});
		return quads;
	}
}

// `bounds`: the plane rectangle [u0, v0, u1, v1] in plane units, `unit` metres per plane unit. A `dom` item is a
// canvas painted by `draw(ctx, k)` at k canvas px per plane unit.
class Item {
	constructor(layer, pos, {rotates = true, cls = '', dom = false} = {}) {
		this.pos = pos;
		this.rotates = rotates;
		this.dom = dom;
		this.visible = false;
		this.k = 0;
		this.dirty = true;
		this.bounds = [0, 0, 1, 1];
		this.unit = 1;
		if (dom) {
			this.canvas = document.createElement('canvas');
			if (cls) this.canvas.className = cls;
			this.canvas.classList.add('hidden');
			layer.appendChild(this.canvas);
		}
	}

	show(on) {
		if (on === this.visible) return;
		this.visible = on;
		this.dirty = true;
		if (this.canvas) this.canvas.classList.toggle('hidden', !on);
	}
}

class TextItem extends Item {
	constructor(layer, font, pos, {width = 1, scale = 1, wrapCount = WRAP, letterSpacing = 0, lineHeight, color = '#FAFAFA', ...rest} = {}) {
		super(layer, pos, rest);
		this.font = font;
		this.unit = textScale(width, wrapCount, font.widthFactor) * scale;
		this.opts = {letterSpacing, lineHeight: lineHeight || font.lineHeight, wrapWidth: 0};
		this.color = color;
		this.text = null;
		this.quads = [];
	}

	setText(text) {
		if (text === this.text) return;
		this.text = text;
		this.quads = this.font.layout(text, this.opts);
		let u0 = Infinity;
		let v0 = Infinity;
		let u1 = -Infinity;
		let v1 = -Infinity;
		for (const q of this.quads) {
			u0 = Math.min(u0, q.u);
			u1 = Math.max(u1, q.u + q.w);
			v0 = Math.min(v0, q.v - q.h);
			v1 = Math.max(v1, q.v);
		}
		this.bounds = this.quads.length ? [u0, v0, u1, v1] : [0, 0, 1, 1];
		this.dirty = true;
		this.placed = false;
	}

	draw(ctx, k) {
		const [u0, , , v1] = this.bounds;
		ctx.imageSmoothingEnabled = true;
		ctx.imageSmoothingQuality = 'high';
		for (const q of this.quads) {
			ctx.drawImage(this.font.atlas, q.g.x, q.g.y, q.w, q.h, (q.u - u0) * k, (v1 - q.v) * k, q.w * k, q.h * k);
		}
		if (this.color !== '#FFFFFF') {
			ctx.globalCompositeOperation = 'source-in';
			ctx.fillStyle = this.color;
			ctx.fillRect(0, 0, ctx.canvas.width, ctx.canvas.height);
			ctx.globalCompositeOperation = 'source-over';
		}
	}

	// `dv`: metres down
	emit(out, frame, opacity = 1, dv = 0) {
		const c = rgb(this.color);
		for (const q of this.quads) {
			const g = q.g;
			const uv = [g.x / this.font.scaleW, g.y / this.font.scaleH, (g.x + g.width) / this.font.scaleW, (g.y + g.height) / this.font.scaleH];
			frame.quad(out, q.u * this.unit, q.v * this.unit - dv, q.w * this.unit, q.h * this.unit, 0, opacity, uv, [c[0], c[1], c[2], 1], [0, 0, 0, 0], [0, 0, 0, 0]);
		}
	}
}

// The JS energy shader: the filled part (1, e, e), the rest black, opaque.
class EnergyBar extends Item {
	constructor(layer, pos) {
		super(layer, pos);
		this.unit = 0.01;
		this.bounds = [-75, -2.5, 75, 2.5];
		this.energy = -1;
	}

	set(e) {
		e = Math.round(e * 1000) / 1000;
		if (e === this.energy) return;
		this.energy = e;
		this.dirty = true;
	}

	emit(out, frame, opacity) {
		const e = Math.max(0, Math.min(1, this.energy));
		const w = 1.5;
		const none = [0, 0, 0, 0];
		const nouv = [0, 0, 0, 0];
		if (e > 0) frame.quad(out, -w / 2, 0.025, w * e, 0.05, 1, opacity, nouv, [1, this.energy, this.energy, 1], none, none);
		if (e < 1) frame.quad(out, -w / 2 + w * e, 0.025, w * (1 - e), 0.05, 1, opacity, nouv, [0, 0, 0, 1], none, none);
	}
}

// The JS ring shader (radiusInner 0.7 / radiusOuter 1 on the squared uv radius): filled clockwise from 9 o'clock,
// animated over 100 ms.
class Ring extends Item {
	constructor(layer, pos) {
		super(layer, pos);
		this.unit = 0.0025;
		this.bounds = [-100, -100, 100, 100];
		this.progress = 0;
		this.target = 0;
		this.from = 0;
		this.since = 0;
	}

	set(p, now) {
		if (p === this.target) return;
		this.from = this.progress;
		this.target = p;
		this.since = now;
	}

	tick(now) {
		const a = Math.min(1, (now - this.since) / 100);
		const p = this.from + (this.target - this.from) * a;
		if (p !== this.progress) {
			this.progress = p;
			this.dirty = true;
		}
	}

	emit(out, frame, opacity) {
		if (this.progress <= 0) return;
		frame.quad(out, -0.25, 0.25, 0.5, 0.5, 2, opacity, [0, 0, 0, 0], [136 / 255, 136 / 255, 170 / 255, 1], [0, 0, 0, 0], [0.7, Math.min(1, this.progress), 0, 0]);
	}
}

// A 1 x 0.27 m slice9 panel in the scene, with a transparent DOM canvas over it for the clicks.
class Button extends Item {
	constructor(layer, font, pos, text, onClick) {
		super(layer, pos, {dom: true});
		this.canvas.id = 'restartButton';
		this.canvas.style.opacity = '0';
		this.unit = 0.0025;
		this.bounds = [-200, -54, 200, 54];
		this.label = new TextItem(null, font, pos, {width: 1, wrapCount: 17, letterSpacing: 1});
		this.label.setText(text);
		this.hover = false;
		this.canvas.addEventListener('click', e => {
			e.stopPropagation();
			onClick();
		});
		this.canvas.addEventListener('mouseenter', () => ((this.hover = true), (this.dirty = true)));
		this.canvas.addEventListener('mouseleave', () => ((this.hover = false), (this.dirty = true)));
	}

	// the hit area stays blank: the engine draws the panel
	draw() {}

	emit(out, frame, opacity) {
		const border = this.hover ? rgb('#FAFAFA') : rgb('#CCCCCC');
		frame.quad(out, -0.5, 0.135, 1, 0.27, 3, opacity, [0, 0, 0, 0], [0, 0, 0, 0.6], [border[0], border[1], border[2], 1], [400, 108, 6, 20]);
		// the label entity sits at (0, -0.08) on the button
		this.label.emit(out, frame, opacity, 0.08);
	}
}

export class Hud {
	constructor(player, settings, {headless = false} = {}) {
		this.headless = headless;
		this.player = player;
		this.settings = settings;
		this.layer = headless ? document.createElement('div') : document.getElementById('hudLayer');
		// kept by a ResizeObserver so place() reads no layout per frame
		const stage = document.getElementById('stage');
		this.stageSize = [window.innerWidth, window.innerHeight];
		if (!headless && window.ResizeObserver) new ResizeObserver(() => (this.stageSize = [stage.clientWidth || 1, stage.clientHeight || 1])).observe(stage);
		this.items = [];
		this.ready = false;
		this.key = '';
		this.worldKey = '';
		this.restart = null;
		this.sessionSince = null;
		this.load = this.loadFont();
	}

	async loadFont() {
		const [json, image] = await Promise.all([
			fetch('assets/fonts/Teko-Bold.json').then(r => r.json()),
			new Promise((resolve, reject) => {
				const img = new Image();
				img.onload = () => resolve(img);
				img.onerror = reject;
				img.src = 'assets/fonts/Teko-Bold.png';
			}),
		]);
		const font = (this.font = new MsdfFont(json, image));
		// this font at the shared atlas's top-left: glyph UVs over the whole atlas
		textAtlas(this.player).put('msdf', 0, 0, font.rgba.width, font.rgba.height, font.rgba.data);
		font.scaleW = ATLAS_W;
		font.scaleH = ATLAS_H;
		const L = this.layer;
		const score = {width: 4, letterSpacing: -2};
		const big = {width: 1, scale: 5, letterSpacing: -2, lineHeight: 40};
		this.score = new TextItem(L, font, [1.8, 0.3, 4], score);
		this.fps = new TextItem(L, font, [1.8, 2.0, 4], score);
		this.misses = new TextItem(L, font, [-1.8, 2.0, 4], big);
		this.combo = new TextItem(L, font, [-1.8, 1.2, 4], big);
		this.accuracy = new TextItem(L, font, [-1.8, 0.3, 4], {...big, lineHeight: undefined});
		this.fcAccuracy = new TextItem(L, font, [-1.8, 0, 4], {width: 1, scale: 3, letterSpacing: -2, lineHeight: 40});
		this.energy = new EnergyBar(L, [0, -0.2, 4]);
		this.multiplier = new TextItem(L, font, [1.8, 1.2, 4], {width: 1, scale: 5, letterSpacing: -2});
		this.ring = new Ring(L, [1.8, 1.37, 4]);
		// the menu title at (0, 3, -2.3) + the button text offset (0, -0.08, 0.01)
		const title = {width: 4, wrapCount: 17, letterSpacing: 1, rotates: false};
		this.title = new TextItem(L, font, [0, 2.92, 2.29], title);
		this.restartButton = new Button(L, font, [0, 1.1, 2], 'RESTART SONG', () => this.restart && this.restart());
		this.restartButton.rotates = false;
		// the loading screen's texts (DOM: shown while no environment renders)
		const loading = {wrapCount: 16, width: 0.65, letterSpacing: 1, rotates: false, dom: true};
		const prompt = {wrapCount: 15, width: 1, letterSpacing: 1, rotates: false, dom: true};
		this.loadingText = new TextItem(L, font, [0, 1.7, 0.999], loading);
		this.gestureText = new TextItem(L, font, [0, 1.68081, 0.99], prompt);
		this.gestureText.setText('CLICK ANYWHERE TO PLAY');
		this.world = [this.score, this.fps, this.misses, this.combo, this.accuracy, this.fcAccuracy, this.energy, this.multiplier, this.ring, this.title, this.restartButton];
		this.items = [this.restartButton, this.loadingText, this.gestureText];
		this.ready = true;
	}

	// Per frame after Player.frame. `ui`: {session, preview (no score HUD nor replay FPS), paused, finished, gesture,
	// loadingText, fps, replayFps}
	update(ui) {
		if (!this.ready) return;
		const now = performance.now();
		const s = this.settings.settings;
		const hud = ui.session && !ui.preview ? this.player.score_hud() : null;
		const showHud = !!hud && hud.length > 0 && s.showHud && s.lightshowMode !== 'full-lightshow';
		if (showHud) {
			const misses = hud[6];
			this.score.setText(String(Math.round(hud[0])).replace(/(\d)(?=(\d{3})+$)/g, '$1 '));
			this.combo.setText('COMBO\n' + hud[4]);
			this.accuracy.setText((hud[7] * 100).toFixed(2));
			this.multiplier.setText(hud[2] + 'x');
			this.misses.setText('Misses\n' + misses);
			this.fcAccuracy.setText('FC ' + (hud[9] * 100).toFixed(2));
			this.energy.set(hud[8]);
			this.ring.set(hud[2] >= 8 ? 1 : hud[3], now);
			this.misses.show(misses > 0);
			this.fcAccuracy.show(misses > 0);
		} else {
			this.misses.show(false);
			this.fcAccuracy.show(false);
		}
		[this.score, this.combo, this.accuracy, this.multiplier, this.energy, this.ring].forEach(i => i.show(showHud));
		this.ring.tick(now);
		this.fps.show(!!ui.session && s.showFps);
		if (s.showFps && ui.fps) this.fps.setText(ui.preview ? `FPS\nyour: ${ui.fps}` : `FPS\nyour: ${ui.fps}\nreplay: ${ui.replayFps}`);
		const statusVisible = s.lightshowMode !== 'full-lightshow';
		const titleText = statusVisible ? ui.finished ? 'THE END' : ui.paused ? 'PAUSED' : '' : '';
		if (titleText) this.title.setText(titleText);
		this.title.show(!!titleText && !!ui.session);
		this.restartButton.show(statusVisible && !!ui.finished);
		this.loadingText.show(statusVisible && !!ui.loadingText);
		if (ui.loadingText) this.loadingText.setText(ui.loadingText);
		this.gestureText.show(statusVisible && !!ui.gesture);
		// the score texts fade in once the song has loaded
		if (ui.session && this.sessionSince === null) this.sessionSince = now;
		if (!ui.session) this.sessionSince = null;
		this.emitWorld(now);
		this.place();
	}

	// The in-world items' quads for Player.set_hud, sent only when something changed.
	emitWorld(now) {
		const cam = this.player.camera_state();
		const hudYaw = cam[8] || 0;
		const fade = this.sessionSince === null ? 0 : fadeIn(now - this.sessionSince);
		let key = `${hudYaw},${fade}`;
		for (const item of this.world) {
			key += item.visible ? `|${item.text !== undefined ? item.text : ''}${item.energy !== undefined ? item.energy : ''}${item.progress !== undefined ? item.progress : ''}${item.hover ? 'h' : ''}` : '|-';
		}
		if (key === this.worldKey) return;
		this.worldKey = key;
		const ry = yawRotation(hudYaw);
		const out = [];
		for (const item of this.world) {
			if (!item.visible) continue;
			const anchor = item.rotates ? ry(item.pos) : item.pos;
			const right = item.rotates ? ry([1, 0, 0]) : [1, 0, 0];
			const frame = {
				// a quad whose top-left is (u, v) metres from the anchor on the item's plane (u right, v up), w x h metres
				quad: (o, u, v, w, h, kind, opacity, uv, color, color2, params) => {
					o.push(anchor[0] + right[0] * u, anchor[1] + v, anchor[2] + right[2] * u, kind);
					o.push(right[0] * w, 0, right[2] * w, opacity);
					o.push(0, -h, 0, 0);
					o.push(...uv, ...color, ...color2, ...params);
				},
			};
			// only the score container's texts fade
			const opacity = item.rotates && item instanceof TextItem ? fade : 1;
			item.emit(out, frame, opacity);
		}
		this.player.set_hud(new Float32Array(out));
	}

	// Places the visible DOM items: a canvas re-renders when its content or on-screen scale changed; transforms are
	// written only when the camera, the viewport or an item changed.
	place() {
		if (this.headless) return;
		const cam = this.player.camera_state();
		const [W, H] = this.stageSize;
		const dpr = window.devicePixelRatio || 1;
		const key = `${cam.join(',')},${W},${H}`;
		const moved = key !== this.key;
		this.key = key;
		const [cx, cy, cz, qx, qy, qz, qw, fov, hudYaw] = cam;
		const f = 1 / Math.tan((fov * Math.PI) / 360);
		const aspect = W / H;
		// the inverse camera rotation
		const inv = v => rotate(-qx, -qy, -qz, qw, v);
		const ry = yawRotation(hudYaw);
		for (const item of this.items) {
			if (!item.visible) continue;
			if (!moved && !item.dirty && item.placed) continue;
			const anchor = item.rotates ? ry(item.pos) : item.pos;
			const right = item.rotates ? ry([1, 0, 0]) : [1, 0, 0];
			const vA = inv([anchor[0] - cx, anchor[1] - cy, anchor[2] - cz]);
			if (vA[2] < 0.05) {
				item.canvas.style.transform = 'scale(0)';
				item.placed = true;
				continue;
			}
			// canvas px per plane unit at the anchor's depth, quantized (quarter octaves) so small moves keep the canvas
			const ppm = ((f * H) / 2 / vA[2]) * dpr;
			const k = Math.pow(2, Math.round(Math.log2(Math.max(1e-4, ppm * item.unit)) * 4) / 4);
			const [u0, v0, u1, v1] = item.bounds;
			if (item.dirty || k !== item.k) {
				const c = item.canvas;
				const w = Math.max(1, Math.ceil((u1 - u0) * k));
				const h = Math.max(1, Math.ceil((v1 - v0) * k));
				if (c.width !== w || c.height !== h) {
					c.width = w;
					c.height = h;
					c.style.width = `${w / dpr}px`;
					c.style.height = `${h / dpr}px`;
				} else {
					c.getContext('2d').clearRect(0, 0, w, h);
				}
				item.draw(c.getContext('2d'), k);
				item.k = k;
				item.dirty = false;
			}
			// element px (x right, y down) -> world: origin at the plane rect's top-left, `a` metres per CSS px
			const a = (item.unit * dpr) / k;
			const up = [0, 1, 0];
			const o = [anchor[0] + right[0] * u0 * item.unit + up[0] * v1 * item.unit, anchor[1] + right[1] * u0 * item.unit + up[1] * v1 * item.unit, anchor[2] + right[2] * u0 * item.unit + up[2] * v1 * item.unit];
			const vO = inv([o[0] - cx, o[1] - cy, o[2] - cz]);
			const vX = inv([right[0] * a, right[1] * a, right[2] * a]);
			const vY = inv([-up[0] * a, -up[1] * a, -up[2] * a]);
			// every corner in front of the near plane
			const w0 = vO[2];
			const wx = vX[2] * (item.canvas.width / dpr);
			const wy = vY[2] * (item.canvas.height / dpr);
			if (Math.min(w0, w0 + wx, w0 + wy, w0 + wx + wy) < 0.05) {
				item.canvas.style.transform = 'scale(0)';
				item.placed = true;
				continue;
			}
			// clip -> CSS px: X = (f / aspect · W / 2) x + W / 2 · z, Y = -(f · H / 2) y + H / 2 · z, W = z
			const kx = (f / aspect) * W * 0.5;
			const ky = f * H * 0.5;
			const col = v => [kx * v[0] + W * 0.5 * v[2], -ky * v[1] + H * 0.5 * v[2], 0, v[2]];
			const c0 = col(vX);
			const c1 = col(vY);
			const c3 = col(vO);
			item.canvas.style.transform = `matrix3d(${c0.join(',')},${c1.join(',')},0,0,1,0,${c3.join(',')})`;
			item.placed = true;
		}
	}
}

// by the unit quaternion (x, y, z, w)
function rotate(x, y, z, w, v) {
	const tx = 2 * (y * v[2] - z * v[1]);
	const ty = 2 * (z * v[0] - x * v[2]);
	const tz = 2 * (x * v[1] - y * v[0]);
	return [v[0] + w * tx + (y * tz - z * ty), v[1] + w * ty + (z * tx - x * tz), v[2] + w * tz + (x * ty - y * tx)];
}
