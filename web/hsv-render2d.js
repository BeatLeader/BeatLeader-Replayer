// The Hit scores editor's previews: tmp-text.js layouts drawn into a 2D canvas. The SDF becomes coverage as TextMesh
// Pro's shader makes it (edge at 0.5 - weight), one alpha atlas per weight; each glyph's parallelogram is a canvas
// transform of its atlas rectangle.

import {TmpFont, layoutText, textQuads} from './tmp-text.js';
import {imagePixels} from './text-atlas.js';
import {addArrowGlyphs} from './arrow-glyphs.js';

let loading = null;

// {font, vOffset, normal, bold (alpha canvases), sprites {missed, bad}}
export function loadPreviewFont() {
	if (!loading) {
		loading = (async () => {
			const [json, sdf, missed, bad] = await Promise.all([
				fetch('assets/hitscores/teko-medium-sdf.json').then(r => r.json()),
				imagePixels('assets/hitscores/teko-medium-sdf.png'),
				imagePixels('assets/hitscores/missed-note.png'),
				imagePixels('assets/hitscores/bad-cut-note.png'),
			]);
			const font = new TmpFont(json);
			// HSV's %d arrows sit in a band above the font's atlas (y < 0): these canvases start `vOffset` texels higher
			const arrows = addArrowGlyphs(font);
			const vOffset = Math.max(0, -arrows.y);
			const atlas = weight => {
				const c = document.createElement('canvas');
				c.width = sdf.width;
				c.height = sdf.height + vOffset;
				const ctx = c.getContext('2d');
				const img = ctx.createImageData(c.width, c.height);
				// TMP's coverage at about one screen pixel per texel: saturate((a - (0.5 - weight)) · 3 + 0.5)
				const edge = 0.5 - weight;
				const put = (i, a) => {
					img.data[i * 4] = img.data[i * 4 + 1] = img.data[i * 4 + 2] = 255;
					img.data[i * 4 + 3] = Math.round(Math.min(1, Math.max(0, (a - edge) * 3 + 0.5)) * 255);
				};
				for (let i = 0; i < sdf.width * sdf.height; i++) put(i + vOffset * c.width, sdf.data[i * 4 + 3] / 255);
				for (let y = 0; y < arrows.h; y++) for (let x = 0; x < arrows.w; x++) put((y + arrows.y + vOffset) * c.width + arrows.x + x, arrows.alpha[y * arrows.w + x] / 255);
				ctx.putImageData(img, 0, 0);
				return c;
			};
			const sprite = p => {
				const c = document.createElement('canvas');
				c.width = p.width;
				c.height = p.height;
				const ctx = c.getContext('2d');
				const img = ctx.createImageData(p.width, p.height);
				img.data.set(p.data);
				ctx.putImageData(img, 0, 0);
				return c;
			};
			return {font, vOffset, normal: atlas(font.weightNormal), bold: atlas(font.weightBold), sprites: {missed: sprite(missed), bad: sprite(bad)}};
		})().catch(e => {
			loading = null;
			throw e;
		});
	}
	return loading;
}

const tmp = document.createElement('canvas');

function clearCanvas(canvas, background) {
	const ctx = canvas.getContext('2d');
	ctx.setTransform(1, 0, 0, 1, 0, 0);
	ctx.clearRect(0, 0, canvas.width, canvas.height);
	if (background) {
		ctx.fillStyle = background;
		ctx.fillRect(0, 0, canvas.width, canvas.height);
	}
	return ctx;
}

// Centred in the canvas; rgb: the component's colour (0..1, alpha), opts: tmp-text layout options. Returns px per metre.
export function drawText(canvas, assets, text, rgb, opts, {maxScale = 520, pad = 6, background = null} = {}) {
	const ctx = clearCanvas(canvas, background);
	const quads = textQuads(layoutText(text, assets.font, opts));
	if (!quads.length) return 0;
	let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
	for (const q of quads) {
		for (const p of q.pts) {
			x0 = Math.min(x0, p[0]);
			x1 = Math.max(x1, p[0]);
			y0 = Math.min(y0, p[1]);
			y1 = Math.max(y1, p[1]);
		}
	}
	const W = canvas.width;
	const H = canvas.height;
	const scale = Math.min(maxScale, (W - pad * 2) / Math.max(1e-6, x1 - x0), (H - pad * 2) / Math.max(1e-6, y1 - y0));
	const cx = W / 2 - ((x0 + x1) / 2) * scale;
	const cy = H / 2 + ((y0 + y1) / 2) * scale;
	const P = p => [cx + p[0] * scale, cy - p[1] * scale];
	const byte = v => Math.round(Math.min(1, Math.max(0, v)) * 255);
	const base = [byte(rgb[0]), byte(rgb[1]), byte(rgb[2])];
	const fa = byte(rgb[3] === undefined ? 1 : rgb[3]);
	const tctx = tmp.getContext('2d');
	for (const q of quads) {
		const c = q.color || base;
		const a = Math.min(fa, q.alpha === null || q.alpha === undefined ? 255 : q.alpha) / 255;
		if (a <= 0) continue;
		const [tl, bl, tr] = q.pts.map(P);
		const fill = `rgba(${c[0]},${c[1]},${c[2]},${a})`;
		if (q.solid) {
			ctx.setTransform(1, 0, 0, 1, 0, 0);
			ctx.fillStyle = fill;
			ctx.beginPath();
			ctx.moveTo(tl[0], tl[1]);
			ctx.lineTo(tr[0], tr[1]);
			ctx.lineTo(tr[0] + bl[0] - tl[0], tr[1] + bl[1] - tl[1]);
			ctx.lineTo(bl[0], bl[1]);
			ctx.fill();
			continue;
		}
		const [u0, v0, u1, v1] = q.uv;
		const sw = Math.max(1, Math.ceil(u1 - u0));
		const sh = Math.max(1, Math.ceil(v1 - v0));
		if (tmp.width < sw || tmp.height < sh) {
			tmp.width = Math.max(tmp.width, sw);
			tmp.height = Math.max(tmp.height, sh);
		}
		tctx.globalCompositeOperation = 'source-over';
		tctx.clearRect(0, 0, sw, sh);
		tctx.drawImage(q.bold ? assets.bold : assets.normal, u0, v0 + (assets.vOffset || 0), u1 - u0, v1 - v0, 0, 0, u1 - u0, v1 - v0);
		tctx.globalCompositeOperation = 'source-in';
		tctx.fillStyle = fill;
		tctx.fillRect(0, 0, sw, sh);
		ctx.setTransform(tr[0] - tl[0], tr[1] - tl[1], bl[0] - tl[0], bl[1] - tl[1], tl[0], tl[1]);
		ctx.drawImage(tmp, 0, 0, u1 - u0, v1 - v0, 0, 0, 1, 1);
	}
	ctx.setTransform(1, 0, 0, 1, 0, 0);
	return scale;
}

// The game's MISS / X sprite, centred.
export function drawSprite(canvas, assets, name, {background = null} = {}) {
	const ctx = clearCanvas(canvas, background);
	const img = assets.sprites[name];
	const s = Math.min((canvas.width - 12) / img.width, (canvas.height - 12) / img.height);
	ctx.drawImage(img, (canvas.width - img.width * s) / 2, (canvas.height - img.height * s) / 2, img.width * s, img.height * s);
}
