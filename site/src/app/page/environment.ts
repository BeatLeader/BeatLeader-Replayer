// The environment pack the scene plays in, streamed into the player; the video screen's map cover.
import {yieldTask} from '../loader.ts';
import {takePack} from '../pack.ts';
import {bsr, page, type Load} from './state.ts';

// Pushing inflated pack bytes yields a task after this many ms, keeping the page's frames and fetches going.
const ENV_PUSH_SLICE_MS = 8;

// The next animation frame; in a hidden tab (no frames there) the next task, so a replay opened there still loads and
// plays. A tab hidden while waiting moves on at the change.
export function nextFrame(): Promise<void> {
	return new Promise(resolve => {
		if (document.hidden) return setTimeout(resolve, 0);
		const done = new AbortController();
		const go = () => (done.abort(), resolve());
		requestAnimationFrame(go);
		document.addEventListener('visibilitychange', go, {signal: done.signal});
	});
}

// Cinema's override, else the map's own; null before a map.
export function mapScene(): string | null {
	const l = page.load;
	return (l && (l.cinemaScene || l.scene)) || null;
}

export async function loadEnvironment(env: string): Promise<void> {
	if (page.loadedEnv === env) return;
	if (page.envLoading && page.envLoading.env === env) return page.envLoading.promise;
	const player = page.player;
	// one pack streams into the player at a time: another one still loading finishes first
	const previous = page.envLoading ? page.envLoading.promise.catch(() => {}) : null;
	const promise = (async () => {
		if (previous) await previous;
		if (page.loadedEnv === env) return;
		const t = performance.now();
		// once the pack's tables and geometry are in, the scene is begun and the first step_env starts every pipeline's
		// compile while the texture levels keep arriving
		const stream = takePack(env);
		player.env_stream_begin();
		let begun: number | null = null;
		let pushMs = 0;
		let slice = performance.now();
		for (let chunk; (chunk = await stream.next()); ) {
			const a = performance.now();
			const state = player.env_push(chunk);
			if (state >= 1 && begun === null) begun = performance.now();
			pushMs += performance.now() - a;
			// the first step starts the compiles; later ones set the session's light show up on the pack's tables
			if (state >= 1) player.step_env(3);
			if (performance.now() - slice > ENV_PUSH_SLICE_MS) {
				await yieldTask();
				slice = performance.now();
			}
		}
		player.env_stream_end();
		const fetched = performance.now();
		let stats;
		while (!(stats = player.step_env(3))) await nextFrame();
		bsr.envStats = stats;
		page.loadedEnv = env;
		bsr.env = env;
		if (page.switches) page.switches.environment(env, mapScene());
		// ms from this load's start (negative request: started ahead); pushMs: the main thread's share
		bsr.envLoad = {at: Math.round(t), requestMs: Math.round(stream.startedAt - t), tablesMs: Math.round((begun as number) - t), fetchMs: Math.round(fetched - t), loadMs: Math.round(performance.now() - t), pushMs: Math.round(pushMs), bytes: stream.bytes};
	})();
	page.envLoading = {env, promise};
	try {
		await promise;
	} finally {
		if (page.envLoading && page.envLoading.promise === promise) page.envLoading = null;
	}
}

// The video screen (pyro) shows the map's cover when the map has no event of the screen's type, else it is cleared (the
// environment stays loaded across replays).
export async function videoCover(l: Load) {
	const player = page.player;
	const screen = player.video_screen();
	if (screen === 0) return;
	let image: {data: Uint8Array; width: number; height: number} | null = null;
	if (screen === 1) {
		const bytes = await l.loader.coverBytes();
		if (bytes && l === page.load) image = await decodeImage(bytes).catch(e => (console.warn('cover', e), null));
	}
	if (l !== page.load) return;
	if (image) player.set_video_cover(image.data, image.width, image.height);
	else player.set_video_cover(new Uint8Array(0), 0, 0);
	bsr.videoCover = image ? {width: image.width, height: image.height} : null;
}

// RGBA8 as stored, as the game's MediaAsyncLoader reads it (no colour conversion, no premultiply). Exact for opaque
// pixels: the 2D canvas premultiplies translucent ones internally.
async function decodeImage(bytes: Uint8Array): Promise<{data: Uint8Array; width: number; height: number}> {
	const bitmap = await createImageBitmap(new Blob([bytes as BlobPart]), {colorSpaceConversion: 'none', premultiplyAlpha: 'none'});
	const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
	const ctx = canvas.getContext('2d', {willReadFrequently: true})!;
	ctx.drawImage(bitmap, 0, 0);
	const data = new Uint8Array(ctx.getImageData(0, 0, bitmap.width, bitmap.height).data.buffer);
	const out = {data, width: bitmap.width, height: bitmap.height};
	bitmap.close();
	return out;
}
