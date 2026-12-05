// The load's first requests, started from the page's head while main.js's module graph still loads (main.js imports
// this and takes what is in flight): the wasm, the objects file and, for ?scoreId=, the score, its replay, map folder
// and song, and the environment pack the map plays in.
import init, {map_environment} from './pkg/bsr_web.js';
import {prefetchScore} from './loader.js';
import {dataUrl} from './net.js';
import {DATA} from './data.js';
import {inflateAll, startPack} from './pack.js';
import {Settings, GAME_SETTINGS} from './settings.js';

const params = new URLSearchParams(location.search);
// comparisons with the game (?t=) and benchmarks (?bench) draw the game's view (GAME_SETTINGS)
export const gameView = params.get('bench') !== null || params.get('t') !== null || params.get('gameSettings') === '1';

// The pack replays play in instead of the map's (null: the map's): ?env= beside a replay, else the Environment
// setting's classic stage.
export function envOverride(settings) {
	const chosen = settings.get('environment');
	const selected = chosen && chosen !== 'map' ? DATA.scenes[chosen] || chosen : null;
	if (settings.configuredKeys.has('environment')) return selected;
	const env = params.get('env');
	if (env) return DATA.scenes[env] || env;
	return selected;
}

// index.html's head started its request
export const wasm = init({module_or_path: window.__bsrWasm});
export const sceneIndex = Promise.resolve(DATA.scenes);
export const objects = inflateAll(dataUrl(DATA.objects)).catch(e => (console.warn('objects', e), null));

// no scene or an unknown one: weave
export function packOf(index, scene) {
	return (scene && index[scene]) || 'weave';
}

// The pack the map plays in, once its info named it; never resolves without a ?scoreId= map folder.
let resolveEarlyPack;
export const earlyPack = new Promise(resolve => (resolveEarlyPack = resolve));

const scoreId = params.get('scoreId');
if (scoreId && navigator.gpu && !params.has('config')) {
	const settings = new Settings(gameView ? GAME_SETTINGS : {});
	const whole = params.get('whole') === '1' || !!settings.get('downloadFilesFirst');
	const override = envOverride(settings);
	if (override) {
		startPack(override);
		resolveEarlyPack(override);
	}
	const onFolderInfo = override ? null : (bytes, mode, difficulty) =>
		Promise.all([wasm, sceneIndex])
			.then(([, index]) => {
				const scene = map_environment(new Uint8Array(bytes), mode || '', difficulty || '');
				if (scene === undefined) return;
				const pack = packOf(index, scene);
				startPack(pack);
				resolveEarlyPack(pack);
			})
			.catch(e => console.warn('early environment', e));
	// a held page (?t=, ?bench) plays no audio
	const song = params.get('t') === null && params.get('bench') === null;
	prefetchScore(scoreId, {whole, first: true, song, mirror: params.get('mirror') !== '0', onFolderInfo});
}

// Made once the requests are out: the constructor blocks the main thread while the audio device opens (85-310 ms in
// Chrome on Windows), which overlaps the wasm's download here.
export const audioContext = new (window.AudioContext || window.webkitAudioContext)({latencyHint: 'interactive', sinkId: 'default'});
