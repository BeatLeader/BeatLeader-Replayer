// The overlay's single glyph atlas, 1024 x 1024 RGBA: the HUD's Teko-Bold MSDF at (0, 0) 512 x 512, the flying-effect
// sprites at (512, 0), the game's Teko-Medium SDF at (0, 512) 1024 x 512 stored as 1 - alpha in RGB (the glyph shader
// reads 0.5 - median(rgb) as the signed distance for both). Uploaded once per animation frame after a change.

export const ATLAS_W = 1024;
export const ATLAS_H = 1024;

const atlases = new WeakMap();

class TextAtlas {
	constructor(player) {
		this.player = player;
		this.rgba = new Uint8Array(ATLAS_W * ATLAS_H * 4);
		this.pending = false;
		this.parts = new Set();
	}

	put(name, x, y, w, h, rgba) {
		for (let row = 0; row < h; row++) {
			this.rgba.set(rgba.subarray(row * w * 4, (row + 1) * w * 4), ((y + row) * ATLAS_W + x) * 4);
		}
		this.parts.add(name);
		if (!this.pending) {
			this.pending = true;
			requestAnimationFrame(() => {
				this.pending = false;
				this.player.set_hud_atlas(ATLAS_W, ATLAS_H, this.rgba);
			});
		}
	}

	has(name) {
		return this.parts.has(name);
	}
}

export function textAtlas(player) {
	let a = atlases.get(player);
	if (!a) {
		a = new TextAtlas(player);
		atlases.set(player, a);
	}
	return a;
}

// As stored: no color space conversion, no premultiplication.
export async function imagePixels(url) {
	const blob = await fetch(url).then(r => {
		if (!r.ok) throw new Error(`${url}: ${r.status}`);
		return r.blob();
	});
	const bmp = await createImageBitmap(blob, {colorSpaceConversion: 'none', premultiplyAlpha: 'none'});
	const canvas = new OffscreenCanvas(bmp.width, bmp.height);
	const ctx = canvas.getContext('2d', {willReadFrequently: true});
	ctx.drawImage(bmp, 0, 0);
	const data = ctx.getImageData(0, 0, bmp.width, bmp.height);
	return {width: bmp.width, height: bmp.height, data: new Uint8Array(data.data.buffer)};
}
