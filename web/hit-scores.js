// The flying score texts and the bad-cut / miss effects of Player.hit_scores' records, as world-space quads for the
// engine's overlay, in one of three looks:
//   - 'game': FlyingScoreEffect, FlyingSpriteEffect and their spawners (prefab values below): the cut score, 0.8 grey,
//     30 % opacity below 90 % of the note's max, the perfect-center line; the MISS / X sprites.
//   - 'master': the JS player's texts and colours (the final score in its judgment's colour, red MISS and X texts, no
//     bomb effect) on the game's effects' motion.
//   - 'hsv': a HitScoreVisualizer config (HitScoreVisualizer by Eris, MIT, github.com/ErisApps/HitScoreVisualizer:
//     FlyingScoreEffectPatch, HsvFlyingEffect, the miss / bad cut patches): the game's effect with the config's text,
//     color, intermediate updates and positions.
// Effects count real time from the frame after they are presented (song time / the replay's time scale). Seek-pure.

import {TmpFont, layoutText, textQuads} from './tmp-text.js';
import {ATLAS_H, ATLAS_W, imagePixels, textAtlas} from './text-atlas.js';
import {judge, pickDisplay} from './hsv-config.js';
import {addArrowGlyphs} from './arrow-glyphs.js';

export const REC = 48;
const KINDS = ['good', 'bad', 'miss', 'bomb'];
const GAMEPLAY = ['normal', 'chainHead', 'chainLink', 'bomb'];

// Unity AnimationCurves [time, value, inSlope, outSlope] (the prefabs' serialized keys; none weighted)
const SCORE_MOVE = [[0, 0, 3.3401878, 3.3401878], [0.18576352, 0.62048507, 1.5404444, 1.5404444], [1, 1, 0, 0]];
const SCORE_FADE = [[0, 0, 0, 0], [0.2, 1, 0, 0], [0.40029904, 1, 0, 0], [1, 0, 0, 0]];
// FlyingSpriteEffect and FlyingTextEffect (HSV's miss / bad-cut texts) share these
const SPRITE_MOVE = [[0, 0, 4.5314064, 4.5314064], [0.15881044, 0.7196346, 1.0496378, 1.0496378], [1, 1, 0, 0]];
const SPRITE_FADE = [[0, 0, 0, 0], [0.15138501, 1, 0.024424182, 0.024424182], [1, 0, 0, 0]];

// FlyingScoreSpawner's duration, NoteCutScoreSpawner's colour, the FlyingScoreEffect prefab's TextMeshPro; its "Line"
// (PerfectCenterCutLine at 100 px / unit) sits at (0, -0.15).
const SCORE_DURATION = 0.7;
const SCORE_COLOR = [0.8, 0.8, 0.8];
export const SCORE_TEXT = {fontSize: 2.2, style: 3, characterSpacing: -2, lineSpacing: -10, align: 'center', vAlign: 'capline', rect: [0.7, 0.7], offset: [-0.01, 0], richText: false};
// the FlyingSpriteSpawners (missed note, bad cut)
const SPRITE = {duration: 0.7, xSpread: 2, y: 1.3, z: 14};
// HsvFlyingEffect.CreatePrefab + GameCoreInstallerHook (on the missed-note sprite spawner's motion)
export const HSV_TEXT = {fontSize: 4.5, style: 3, characterSpacing: 0, lineSpacing: 0, align: 'center', vAlign: 'capline', rect: [20, 5], offset: [0, 0], richText: true, parseCtrl: true};
// the JS player's MISS and X as HitScoreVisualizer text displays
const MASTER_MISS = {text: 'MISS', color: [1, 0, 0, 1]};
const MASTER_BAD = {text: 'X', color: [1, 0, 0, 1]};

// Unity's AnimationCurve.Evaluate (cubic Hermite per segment, clamped outside)
function curve(keys, t) {
	if (t <= keys[0][0]) return keys[0][1];
	const last = keys[keys.length - 1];
	if (t >= last[0]) return last[1];
	let i = 1;
	while (keys[i][0] < t) i++;
	const [t0, v0, , o0] = keys[i - 1];
	const [t1, v1, i1] = keys[i];
	const dt = t1 - t0;
	const s = (t - t0) / dt;
	const s2 = s * s;
	const s3 = s2 * s;
	return (2 * s3 - 3 * s2 + 1) * v0 + (s3 - 2 * s2 + s) * o0 * dt + (-2 * s3 + 3 * s2) * v1 + (s3 - s2) * i1 * dt;
}

// a stable 0..1 per effect (HSV's random pick)
function hash01(n, salt) {
	let x = (n * 2654435761 + salt * 40503) >>> 0;
	x ^= x >>> 16;
	x = Math.imul(x, 2246822507) >>> 0;
	x ^= x >>> 13;
	x = Math.imul(x, 3266489909) >>> 0;
	x ^= x >>> 16;
	// `^=` yields a signed int32
	return (x >>> 0) / 4294967296;
}

// quaternion [x, y, z, w] times vector
function rot(q, v) {
	const [x, y, z, w] = q;
	const tx = 2 * (y * v[2] - z * v[1]);
	const ty = 2 * (z * v[0] - x * v[2]);
	const tz = 2 * (x * v[1] - y * v[0]);
	return [v[0] + w * tx + (y * tz - z * ty), v[1] + w * ty + (z * tx - x * tz), v[2] + w * tz + (x * ty - y * tx)];
}
const inv = q => [-q[0], -q[1], -q[2], q[3]];
const lerp3 = (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];

export function decode(a, k) {
	const o = k * REC;
	const v3 = i => [a[o + i], a[o + i + 1], a[o + i + 2]];
	return {
		kind: KINDS[a[o]],
		gameplay: GAMEPLAY[a[o + 1]],
		event: a[o + 2],
		spawn: a[o + 3],
		animStart: a[o + 4],
		position: v3(5),
		rotation: [a[o + 8], a[o + 9], a[o + 10], a[o + 11]],
		before: a[o + 12],
		center: a[o + 13],
		after: a[o + 14],
		afterSpawn: a[o + 15],
		afterFinal: a[o + 16],
		finished: a[o + 17] > 0.5,
		finishedSpawn: a[o + 18] > 0.5,
		definition: [a[o + 19], a[o + 20], a[o + 21], a[o + 22], a[o + 23], a[o + 24]],
		cutNormal: v3(25),
		notePosition: v3(28),
		cutPoint: v3(31),
		saberTypeOk: a[o + 34] > 0.5,
		color: a[o + 38],
		noteTime: a[o + 39],
		finish: a[o + 40],
		late: a[o + 41] > 0.5,
		ordinal: a[o + 42],
		at: a[o + 43],
		masterAt: a[o + 44],
		masterPosition: v3(45),
	};
}

export class HitScores {
	constructor(player, settings, {gameView = false, context = () => null} = {}) {
		this.player = player;
		this.settings = settings;
		this.gameView = gameView;
		// the score JSON's validContexts (golf inverts the master look's colours)
		this.context = context;
		this.entry = {kind: 'master', config: null};
		this.tmp = null;
		this.loading = null;
		this.cache = new Map();
		this.shown = false;
		this.floorAbove = true;
		this.sprites = {};
	}

	// {kind: 'game' | 'master' | 'hsv', config (an hsv-config.js model; the master look's judgments too)}
	setEntry(entry) {
		this.entry = entry;
		this.cache.clear();
	}

	enabled() {
		return !!this.settings.get('hitScores');
	}

	load() {
		if (this.loading) return this.loading;
		const atlas = textAtlas(this.player);
		this.loading = (async () => {
			const [fontJson, sdf, missed, bad, line] = await Promise.all([
				fetch('assets/hitscores/teko-medium-sdf.json').then(r => r.json()),
				imagePixels('assets/hitscores/teko-medium-sdf.png'),
				imagePixels('assets/hitscores/missed-note.png'),
				imagePixels('assets/hitscores/bad-cut-note.png'),
				imagePixels('assets/hitscores/perfect-center-cut-line.png'),
			]);
			// TMP's SDF as 1 - alpha in rgb (the overlay's glyph shader reads 0.5 - median(rgb))
			const px = new Uint8Array(sdf.width * sdf.height * 4);
			for (let i = 0; i < sdf.width * sdf.height; i++) {
				const v = 255 - sdf.data[i * 4 + 3];
				px[i * 4] = px[i * 4 + 1] = px[i * 4 + 2] = v;
				px[i * 4 + 3] = 255;
			}
			atlas.put('tmp', 0, 512, sdf.width, sdf.height, px);
			const font = new TmpFont(fontJson);
			font.atlasX = 0;
			font.atlasY = 512;
			// HSV's %d arrows (none of the game's fonts has them)
			const arrows = addArrowGlyphs(font);
			const ap = new Uint8Array(arrows.w * arrows.h * 4);
			for (let i = 0; i < arrows.w * arrows.h; i++) {
				ap[i * 4] = ap[i * 4 + 1] = ap[i * 4 + 2] = 255 - arrows.alpha[i];
				ap[i * 4 + 3] = 255;
			}
			atlas.put('tmp-arrows', font.atlasX + arrows.x, font.atlasY + arrows.y, arrows.w, arrows.h, ap);
			this.tmp = font;
			let x = 512;
			for (const [name, img, ppu] of [['missed', missed, 150], ['bad', bad, 100], ['line', line, 100]]) {
				atlas.put('sprite-' + name, x, 0, img.width, img.height, img.data);
				this.sprites[name] = {x, y: 0, w: img.width, h: img.height, size: [img.width / ppu, img.height / ppu]};
				x += img.width + 2;
			}
		})().catch(e => {
			console.warn('hit scores', e);
			this.loading = null;
		});
		return this.loading;
	}

	// Per frame before Player.frame; `session`: a replay plays.
	frame(time, session) {
		if (!session || !this.enabled()) {
			if (this.shown) {
				this.player.set_hit_score_quads(new Float32Array(0));
				this.shown = false;
			}
			return;
		}
		if (!this.tmp) {
			this.load();
			return;
		}
		this.floorAbove = this.player.floor_type() !== 0;
		const kind = this.entry.kind;
		// 3: the longest an effect lives (song s): the game's 0.7 s real (+ two frames)
		const recs = this.player.hit_scores(time, 3);
		const n = Math.floor(recs.length / REC);
		const timeScale = recs.length ? recs[recs.length - 1] : 1;
		const out = [];
		for (let k = 0; k < n; k++) this.gameOrHsv(out, decode(recs, k), time, timeScale, kind === 'hsv' ? this.entry.config : null, kind === 'master');
		if (out.length || this.shown) this.player.set_hit_score_quads(new Float32Array(out));
		this.shown = out.length > 0;
	}

	gameOrHsv(out, r, time, timeScale, config, master) {
		if (time < r.spawn) return;
		const elapsed = Math.max(0, time - r.animStart) / (timeScale || 1);
		if (r.kind === 'good') {
			if (elapsed >= SCORE_DURATION) return;
			this.flyingScore(out, r, time, elapsed / SCORE_DURATION, config, master);
			return;
		}
		if (elapsed >= SPRITE.duration) return;
		if ((r.kind === 'bad' || r.kind === 'bomb') && r.late) return;
		// (the JS player shows nothing for a bomb hit)
		if (master && r.kind === 'bomb') return;
		const t = elapsed / SPRITE.duration;
		// null: the game's sprite
		const display = master ? (r.kind === 'miss' ? MASTER_MISS : MASTER_BAD) : config ? pickDisplay(config, r.kind, r.saberTypeOk, r.ordinal, hash01(r.event, 7)) : null;
		const start = r.position;
		const local = rot(inv(r.rotation), start);
		const target = rot(r.rotation, [(local[0] < 0 ? -1 : 1) * SPRITE.xSpread, SPRITE.y, SPRITE.z]);
		const p = lerp3(start, target, curve(SPRITE_MOVE, t));
		const fade = curve(SPRITE_FADE, t);
		if (display) {
			const layout = this.text(display.text || '', HSV_TEXT);
			this.emitTmp(out, layout, p, r.rotation, display.color, fade);
			return;
		}
		const s = this.sprites[r.kind === 'miss' ? 'missed' : 'bad'];
		const [w, h] = s.size;
		quad(out, p, r.rotation, [-w / 2, h / 2], [w / 2, h / 2], [-w / 2, -h / 2], 4, 1, spriteUv(s), [1, 1, 1, fade], [0, 0, 0, 0]);
	}

	// FlyingScoreEffect (+ FlyingScoreEffectPatch with a config)
	flyingScore(out, r, time, t, config, master) {
		const d = r.definition;
		const max = d[0] + d[2] + d[4] + d[5];
		let start = r.position;
		// FlyingScoreSpawner.SpawnFlyingScore: the target in the note's lane space at z 7.55 (CloseTo0 floors above ground)
		const local = rot(inv(r.rotation), start);
		const ty = this.floorAbove ? 0.25 - 0.1 : -0.24;
		let target = rot(r.rotation, [local[0], ty, 7.55]);
		const details = (after, total) => ({gameplay: r.gameplay, before: r.before, center: r.center, after, total, max, cutNormal: r.cutNormal, notePosition: r.notePosition, cutPoint: r.cutPoint});
		const cutScore = after => r.before + r.center + after + d[5];
		let text;
		let rgb;
		let alphaMul = 1;
		let line = false;
		if (config) {
			// InitAndPresent: the judgment with assumeMaxPostSwing; HandleCutScoreBufferDidChange (doIntermediateUpdates) and
			// HandleCutScoreBufferDidFinish: the buffer's state (no callbacks when it finished before it was presented)
			let j;
			if (r.finishedSpawn || (!r.finished && !config.doIntermediateUpdates)) {
				j = judge(config, details(config.assumeMaxPostSwing ? d[4] : r.afterSpawn, cutScore(r.afterSpawn)));
			} else {
				j = judge(config, details(r.after, cutScore(r.after)));
			}
			text = j.text;
			rgb = j.color;
			if (config.fixedPosition) {
				start = config.fixedPosition;
				target = config.fixedPosition;
			} else if (config.targetPositionOffset) {
				target = [target[0] + config.targetPositionOffset[0], target[1] + config.targetPositionOffset[1], target[2] + config.targetPositionOffset[2]];
			}
		} else if (master) {
			// the final cut score (the JS player knew it from the replay), coloured by score / max · 115 (golf: 115 minus it)
			const score = cutScore(r.afterFinal);
			text = String(score);
			let rel = (score / max) * 115;
			const ctx = this.context();
			if (ctx && (ctx & 16) === 16) rel = 115 - rel;
			const j = ((this.entry.config && this.entry.config.judgments) || []).find(x => x.threshold <= rel);
			rgb = j ? j.color : [1, 1, 1];
		} else {
			const score = cutScore(r.after);
			text = String(score);
			rgb = SCORE_COLOR;
			alphaMul = score > max * 0.9 ? 1 : 0.3;
			line = r.center === d[0];
		}
		const p = lerp3(start, target, curve(SCORE_MOVE, t));
		const fade = curve(SCORE_FADE, t) * alphaMul;
		if (fade <= 0) return;
		const opts = config ? {...SCORE_TEXT, richText: true, style: this.settings.get('hitScoreItalics') === false ? 0 : 2} : SCORE_TEXT;
		this.emitTmp(out, this.text(text, opts), p, r.rotation, rgb, fade);
		if (line) {
			const s = this.sprites.line;
			const [w, h] = s.size;
			quad(out, p, r.rotation, [-w / 2, -0.15 + h / 2], [w / 2, -0.15 + h / 2], [-w / 2, -0.15 - h / 2], 4, 1, spriteUv(s), [rgb[0], rgb[1], rgb[2], fade], [0, 0, 0, 0]);
		}
	}

	text(text, opts) {
		const key = `${opts.fontSize}|${opts.style}|${opts.richText}|${text}`;
		let q = this.cache.get(key);
		if (!q) {
			if (this.cache.size > 400) this.cache.clear();
			q = textQuads(layoutText(text, this.tmp, opts));
			this.cache.set(key, q);
		}
		return q;
	}

	// Vertex colours are Color32; alpha = min(the fade, the tag's).
	emitTmp(out, quads, p, q, rgb, fade) {
		const font = this.tmp;
		const byte = v => Math.round(Math.min(1, Math.max(0, v)) * 255);
		const base = [byte(rgb[0]), byte(rgb[1]), byte(rgb[2])];
		const fa = byte(fade);
		for (const g of quads) {
			const c = g.color || base;
			const a = Math.min(fa, g.alpha === null || g.alpha === undefined ? 255 : g.alpha);
			if (a <= 0) continue;
			const color = [c[0] / 255, c[1] / 255, c[2] / 255, a / 255];
			const [tl, bl, tr] = g.pts;
			if (g.solid) {
				quad(out, p, q, tl, tr, bl, 1, 1, [0, 0, 0, 0], color, [0, 0, 0, 0]);
				continue;
			}
			const uv = [(g.uv[0] + font.atlasX) / ATLAS_W, (g.uv[1] + font.atlasY) / ATLAS_H, (g.uv[2] + font.atlasX) / ATLAS_W, (g.uv[3] + font.atlasY) / ATLAS_H];
			quad(out, p, q, tl, tr, bl, 0, 1, uv, color, [g.bold ? font.weightBold : font.weightNormal, 1, font.gradientScale, font.softness]);
		}
	}
}

function spriteUv(s) {
	return [s.x / ATLAS_W, s.y / ATLAS_H, (s.x + s.w) / ATLAS_W, (s.y + s.h) / ATLAS_H];
}

// One overlay quad (bsr-engine's HudQuad, 28 floats): the effect plane's points tl / tr / bl placed at p, rotated by q.
function quad(out, p, q, tl, tr, bl, kind, opacity, uv, color, params) {
	const w = v => {
		const r = rot(q, [v[0], v[1], 0]);
		return [p[0] + r[0], p[1] + r[1], p[2] + r[2]];
	};
	const o = w(tl);
	const a = w(tr);
	const b = w(bl);
	out.push(o[0], o[1], o[2], kind, a[0] - o[0], a[1] - o[1], a[2] - o[2], opacity, b[0] - o[0], b[1] - o[1], b[2] - o[2], 0);
	out.push(uv[0], uv[1], uv[2], uv[3], color[0], color[1], color[2], color[3], 0, 0, 0, 0, params[0], params[1], params[2], params[3]);
}
