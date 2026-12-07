// The canvas's size and the GPU's limits on it, the platform's canvas choices.
import {bsr, page, settings, type Frame} from './state.ts';

export const canvas = document.getElementById('view') as HTMLCanvasElement;

// pixelRatio: drawing-buffer pixels per device pixel; the device pixel ratio follows the window, so the size is checked
// every frame. A new size reallocates the frame's targets (~70 bytes per pixel), so it applies once it held for
// CANVAS_SETTLE_MS: a slider or window drag resizes once. The size stays within the device's texture limit and the
// pixel budget (halved after an allocation failed).
const CANVAS_SETTLE_MS = 200;
const CANVAS_BUDGET_PX = 5120 * 2880;
let canvasBudget = CANVAS_BUDGET_PX;
let canvasPending: {w: number; h: number; since: number} | null = null;
export function fitCanvas(now = performance.now()): [number, number] {
	const player = page.player;
	const ratio = (settings.num('pixelRatio') || 1) * (window.devicePixelRatio || 1);
	let w = Math.max(1, Math.round(canvas.clientWidth * ratio));
	let h = Math.max(1, Math.round(canvas.clientHeight * ratio));
	const max = player ? player.max_texture_size() : 8192;
	const k = Math.min(1, max / w, max / h, Math.sqrt(canvasBudget / (w * h)));
	if (k < 1) {
		w = Math.max(1, Math.floor(w * k));
		h = Math.max(1, Math.floor(h * k));
	}
	if (canvas.width === w && canvas.height === h) {
		canvasPending = null;
		return [w, h];
	}
	// before the player draws (the page start): at once
	if (player) {
		if (!canvasPending || canvasPending.w !== w || canvasPending.h !== h) canvasPending = {w, h, since: now};
		if (now - canvasPending.since < CANVAS_SETTLE_MS) return [canvas.width, canvas.height];
	}
	canvasPending = null;
	canvas.width = w;
	canvas.height = h;
	return [w, h];
}

// An allocation failed (out of memory at a large canvas): half the pixels.
export function halveCanvasBudget() {
	if (canvas.width * canvas.height > 1920 * 1080) canvasBudget = Math.max(1920 * 1080, Math.floor((canvas.width * canvas.height) / 2));
}

// Once a second while a replay or map draws: a GPU that can't keep up at a canvas above 1920 x 1080 for SLOW_FOR_MS
// (frames over SLOW_FRAME_MS while this page's own work per frame is under a quarter of that) halves the canvas pixel
// budget, as an allocation failure does. With 4x MSAA at 4K, an 8 GB laptop GPU ran out of the video memory the
// browser's GPU process got: every frame took 50+ ms and other tabs' videos stalled.
const SLOW_FRAME_MS = 40;
const SLOW_FOR_MS = 3000;
// a smaller canvas takes a few seconds to bring the frames back
const SLOW_SETTLE_MS = 8000;
const slowFrames = {at: 0, since: 0, hold: 0};
export function gpuBoundCheck(now: number, frames: Frame[]) {
	if (now - slowFrames.at < 1000 || now < slowFrames.hold) return;
	slowFrames.at = now;
	const px = canvas.width * canvas.height;
	const dts: number[] = [];
	const own: number[] = [];
	for (let i = frames.length - 1, sum = 0; i >= 0 && sum < 1000; i--) {
		sum += frames[i].dt;
		dts.push(frames[i].dt);
		own.push(frames[i].cpu + frames[i].ui);
	}
	const median = (a: number[]) => a.sort((x, y) => x - y)[a.length >> 1];
	if (!(px > 1920 * 1080 && dts.length >= 5 && median(dts) >= SLOW_FRAME_MS && median(own) * 4 <= median(dts))) {
		slowFrames.since = 0;
		return;
	}
	if (!slowFrames.since) slowFrames.since = now;
	if (now - slowFrames.since < SLOW_FOR_MS) return;
	slowFrames.since = 0;
	slowFrames.hold = now + SLOW_SETTLE_MS;
	canvasBudget = Math.max(1920 * 1080, Math.floor(px / 2));
	((bsr.gpuBound as object[] | undefined) || (bsr.gpuBound = [])).push({at: Math.round(now), canvas: [canvas.width, canvas.height], budget: canvasBudget});
	console.warn(`[gpu] frames over ${SLOW_FRAME_MS} ms at ${canvas.width}x${canvas.height}: the canvas pixel budget is now ${canvasBudget}`);
}

// Firefox on Windows leaks every presented frame of its preferred canvas format on NVIDIA (~0.5 GB/s at 1080p 60 Hz,
// bug 2094407): 'safe' presents rgba8unorm through a pump (slower), 'fast' the preferred format; 'auto' is fast on AMD
// only. The vendor from a throwaway WebGL context's renderer string (Firefox sanitizes it but keeps the vendor).
export function firefoxFastCanvas(): boolean {
	const ua = navigator.userAgent || '';
	if (!/Firefox\//.test(ua) || !/Windows/.test(ua)) return false;
	const mode = settings.get('firefoxCanvas');
	if (mode === 'fast') return true;
	if (mode === 'safe') return false;
	let renderer = '';
	try {
		const gl = document.createElement('canvas').getContext('webgl2') || document.createElement('canvas').getContext('webgl');
		if (gl) {
			const info = gl.getExtension('WEBGL_debug_renderer_info');
			renderer = String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER) || '');
			const lose = gl.getExtension('WEBGL_lose_context');
			if (lose) lose.loseContext();
		}
	} catch {}
	const amd = /\b(AMD|ATI|Radeon)\b/i.test(renderer);
	console.log(`[canvas] Firefox on Windows, ${mode || 'auto'}: ${amd ? 'AMD: the fast canvas' : 'the leak-free canvas'} (${renderer.slice(0, 80)})`);
	return amd;
}

// WebKit's WebGPU (every iOS browser too), for its render bundle handling. No \b before the engines' names: headless
// Chrome says "HeadlessChrome/"; "CriOS/" / "FxiOS/" / "EdgiOS/" still don't match.
export function webKit(): boolean {
	const ua = navigator.userAgent || '';
	return /AppleWebKit\//.test(ua) && !/(Chrome|Chromium|Edg|OPR|Firefox)\//.test(ua);
}
