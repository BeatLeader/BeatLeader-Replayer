// The page's error box (#error, ../../islands/page): a load's failure, an engine panic, a lost graphics device. Its
// display is the protocol with the page head's start guard (app.html): 'flex' while the page shows its own box.
import {mountErrorBox, type ErrorContent} from '../../islands/page/page-view.svelte.ts';
import type {Player} from '../pkg/bsr_web.js';
import {bsr, currentTime, page, settings, vivifyOff} from './state.ts';

const host = document.getElementById('error')!;
let mounted = false;

function show(content: ErrorContent) {
	if (!mounted) {
		mounted = true;
		mountErrorBox(host, page.view);
	}
	page.view.error = content;
	host.style.display = 'flex';
}

export function hideError() {
	host.style.display = 'none';
}

// the head's start guard showed its box while the player started: it goes
export function hideStartGuard() {
	if ((window as unknown as {__bsrStartShown?: boolean}).__bsrStartShown) hideError();
}

export function fail(message: string) {
	if (crashed()) return;
	show({kind: 'message', text: message});
	bsr.error = message;
}

// A map preview's error offers the start page (its Maps field) under the message.
export function failPreview(message: string, back: () => void) {
	show({kind: 'preview', text: message, back});
}

// An engine panic leaves its message in globalThis.__bsrPanic before the trap reaches the page ("RuntimeError:
// unreachable executed"); the player is unusable after it (its objects stay borrowed). True when a panic happened.
let crashShown = false;
export function crashed(): boolean {
	const panic = (globalThis as {__bsrPanic?: string}).__bsrPanic;
	if (!panic) return false;
	if (crashShown) return true;
	crashShown = true;
	bsr.error = 'panic: ' + panic;
	crashBox('The player crashed:', panic);
	return true;
}

// A panic or a lost device: the song paused, the message, Reload at the replay's time.
function crashBox(heading: string, message: string) {
	try {
		page.song.pause();
	} catch {}
	const reload = (noVivify: boolean) => {
		const url = new URL(location.href);
		if (page.load && page.load.started) url.searchParams.set('time', String(Math.round(currentTime() * 1000)));
		if (noVivify) url.searchParams.set('vivify', '0');
		location.replace(url.toString());
	};
	show({kind: 'crash', heading, message, reload: () => reload(false), withoutVivify: page.load && page.load.vivifyMap && !vivifyOff ? () => reload(true) : null});
}

// a trap outside the frame loop's and the loads' catches
window.addEventListener('error', e => e.error instanceof WebAssembly.RuntimeError && crashed());
window.addEventListener('unhandledrejection', e => e.reason instanceof WebAssembly.RuntimeError && crashed());

// From then on no call reaches the player (guardPlayer) and the error box shows the reason; a resolution scale above 1
// reloads at 1 instead. (Safari: wgpu's buffers over a lost device throw inside a call, leaving the player borrowed.)
let deviceLost: string | null = null;
export function deviceLostNow(reason: string) {
	if (deviceLost !== null) return;
	deviceLost = reason || 'unknown';
	gpuLost = true;
	bsr.error = 'device lost: ' + deviceLost;
	console.error('[gpu] device lost: ' + deviceLost);
	const scaled = (settings.num('pixelRatio') || 1) > 1;
	if (!scaled) {
		crashBox('The graphics device was lost:', deviceLost);
		return;
	}
	try {
		page.song.pause();
	} catch {}
	fail('The graphics device was lost (' + deviceLost + '). Reloading at resolution scale 1...');
	settings.set('pixelRatio', 1);
	const url = new URL(location.href);
	if (page.load && page.load.started) url.searchParams.set('time', String(Math.round(currentTime() * 1000)));
	setTimeout(() => location.replace(url.toString()), 1500);
}

// A panicked call leaves the player borrowed: every later call would throw "recursive use of an object detected".
export function playerDead(): boolean {
	return deviceLost !== null || !!(globalThis as {__bsrPanic?: string}).__bsrPanic;
}

// Once the player is gone its methods answer undefined without calling in.
export function guardPlayer(p: Player): Player {
	return new Proxy(p, {
		get(target, key) {
			const v = Reflect.get(target, key);
			if (typeof v !== 'function') return v;
			return (...args: unknown[]) => (playerDead() ? undefined : v.apply(target, args));
		},
	});
}

// Once per frame: an uncaptured error (out of memory at a large canvas) halves the canvas pixel budget.
let gpuLost = false;
export function gpuStatus(halveBudget: () => void) {
	const st = page.player.gpu_status();
	if (!st || gpuLost) return;
	if (st.startsWith('error')) {
		console.warn('[gpu] ' + st);
		halveBudget();
		return;
	}
	deviceLostNow(st.slice(6, 200));
}
