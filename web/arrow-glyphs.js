// The arrows HitScoreVisualizer's %d writes (DirectionConversion.ToFormattedDirection) as SDF glyphs for Teko-Medium SDF.
// None of the game's static TMP font atlases (Teko and its fallbacks) has them; a modded game draws them with a fallback
// font added at runtime. Built to Teko's metrics: 5-texel padding, gradient scale 6, shaft as thick as its hyphen,
// centred on the math axis (27 above the baseline), 42 wide.
// The band sits at (520, 140) in the overlay's shared atlas, i.e. (520, -372) in the font's own atlas coordinates.

export const ARROWS = [
	[0x2192, 0], // →
	[0x2197, 45], // ↗
	[0x2191, 90], // ↑
	[0x2196, 135], // ↖
	[0x2190, 180], // ←
	[0x2199, 225], // ↙
	[0x2193, 270], // ↓
	[0x2198, 315], // ↘
];

const CELL = 66;
const COLS = 4;
// the glyph rect inside its cell (the 5-texel padding and a 1-texel gutter around it)
const RECT = 54;
const ADVANCE = 42;
const AXIS = 27;
// the right-pointing arrow (y up, centred): shaft 9 thick, head 30 wide and 17 long, 40 long in all
const SHAPE = [
	[-20, -4.5],
	[3, -4.5],
	[3, -15],
	[20, 0],
	[3, 15],
	[3, 4.5],
	[-20, 4.5],
];

export const ARROW_BAND = {x: 520, y: -372, w: COLS * CELL, h: Math.ceil(ARROWS.length / COLS) * CELL};

function segmentDistance(px, py, ax, ay, bx, by) {
	const dx = bx - ax;
	const dy = by - ay;
	const t = Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)));
	return Math.hypot(px - ax - t * dx, py - ay - t * dy);
}

function inside(px, py, poly) {
	let c = false;
	for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
		const [xi, yi] = poly[i];
		const [xj, yj] = poly[j];
		if (yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi) c = !c;
	}
	return c;
}

// Adds the arrows to `font`'s glyph table and returns the band's alpha (0.5 at the edge) to place at band.x / band.y
// in the font's atlas coordinates.
export function addArrowGlyphs(font) {
	const gs = (font.gradientScale || 6) * 2;
	const band = ARROW_BAND;
	const alpha = new Uint8Array(band.w * band.h);
	ARROWS.forEach(([code, deg], k) => {
		const a = (deg * Math.PI) / 180;
		const c = Math.cos(a);
		const s = Math.sin(a);
		const poly = SHAPE.map(([x, y]) => [x * c - y * s, x * s + y * c]);
		const cx0 = (k % COLS) * CELL;
		const cy0 = Math.floor(k / COLS) * CELL;
		for (let y = 0; y < CELL; y++) {
			for (let x = 0; x < CELL; x++) {
				// texel centre, y up
				const px = x + 0.5 - CELL / 2;
				const py = CELL / 2 - (y + 0.5);
				let d = Infinity;
				for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) d = Math.min(d, segmentDistance(px, py, poly[j][0], poly[j][1], poly[i][0], poly[i][1]));
				if (!inside(px, py, poly)) d = -d;
				alpha[(cy0 + y) * band.w + cx0 + x] = Math.round(Math.max(0, Math.min(1, 0.5 + d / gs)) * 255);
			}
		}
		const m = (CELL - RECT) / 2;
		// centred ADVANCE / 2 right of the pen, AXIS above the baseline
		font.glyphs.set(code, {x: band.x + cx0 + m, y: band.y + cy0 + m, w: RECT, h: RECT, bx: ADVANCE / 2 - RECT / 2, by: AXIS + RECT / 2, adv: ADVANCE, scale: 1});
	});
	return {...band, alpha};
}
