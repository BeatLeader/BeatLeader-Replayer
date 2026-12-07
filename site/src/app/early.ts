// The load's first requests, started from the page's head while main.ts's module graph still loads (main.ts imports
// this and takes what is in flight): the wasm, the objects file and, for ?scoreId=, the score, its replay, map folder
// and song, and the environment pack the map plays in. All of it waits for the boot package (./boot-pkg.ts: the URL's
// and the settings' rules, the environment packs), whose wasm the head requested first.
import * as boot from './boot-pkg.ts';
import DATA from '../../../shared/data.json' with {type: 'json'};
import {prefetchScore} from './loader.ts';
import {dataUrl} from './net.ts';
import {inflateAll, startPack} from './pack.ts';
import init, {map_environment} from './pkg/bsr_web.js';
import {GAME_SETTINGS, Settings} from './settings.ts';

const params = new URLSearchParams(location.search);
const scenes = new boot.SceneIndex(JSON.stringify(DATA.scenes));
// comparisons with the game (?t=) and benchmarks (?bench) draw the game's view (GAME_SETTINGS)
export const gameView = params.get('bench') !== null || params.get('t') !== null || params.get('gameSettings') === '1';

// The pack replays play in instead of the map's (null: the map's): ?env= beside a replay, else the Environment
// setting's classic stage.
export function envOverride(settings: Settings): string | null {
	return scenes.env_override(JSON.stringify(settings.get('environment') ?? null), settings.configured('environment'), params.get('env') ?? undefined) ?? null;
}

// index.html's head started its request
export const wasm = init({module_or_path: (window as unknown as {__bsrWasm: Promise<Response>}).__bsrWasm});
export const objects: Promise<Uint8Array | null> = inflateAll(dataUrl(DATA.objects)).catch((e: unknown) => (console.warn('objects', e), null));

// no scene or an unknown one: weave
export const packOf = (scene: string | null | undefined): string => scenes.pack_of(scene ?? undefined);

// the first scene of a pack
export const sceneOfPack = (pack: string): string | null => scenes.scene_of(pack) ?? null;

// The pack the map plays in, once its info named it; never resolves without a ?scoreId= map folder.
let resolveEarlyPack: (pack: string) => void;
export const earlyPack = new Promise<string>(resolve => (resolveEarlyPack = resolve));

const scoreId = params.get('scoreId');
if (scoreId && navigator.gpu && !params.has('config')) {
	const settings = new Settings(gameView ? GAME_SETTINGS : {});
	const whole = params.get('whole') === '1' || !!settings.get('downloadFilesFirst');
	const override = envOverride(settings);
	if (override) {
		startPack(override);
		resolveEarlyPack!(override);
	}
	const onFolderInfo = override
		? null
		: (bytes: ArrayBuffer | Uint8Array, mode: string, difficulty: string) =>
				wasm
					.then(() => {
						const scene = map_environment(new Uint8Array(bytes), mode || '', difficulty || '');
						if (scene === undefined) return;
						const pack = packOf(scene);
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
export const audioContext = new (window.AudioContext || (window as unknown as {webkitAudioContext: typeof AudioContext}).webkitAudioContext)({latencyHint: 'interactive', sinkId: 'default'} as AudioContextOptions);
