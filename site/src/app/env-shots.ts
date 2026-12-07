// Environment screenshots for the start page and the loading screen: the manifest maps each environment pack name to
// its pictures in two widths. Everything loads lazily at low priority so nothing here delays a replay load.
const BASE = 'assets/env-shots/';

export interface Shot {
	env: string;
	large: string;
	small: string;
}

// A picture as an island draws it (<img src data-env class:shown>): `wanted` the picture last asked for, which a later
// ask replaces while it decodes.
export interface ShotLayer {
	src?: string;
	env?: string;
	shown: boolean;
	wanted?: string;
}

interface Manifest {
	shots?: Record<string, {large: string; small: string}[]>;
}

let manifest: Promise<Manifest | null> | null = null;

function load(): Promise<Manifest | null> {
	if (!manifest) {
		manifest = fetch(BASE + 'manifest.json', {priority: 'low'})
			.then(r => (r.ok ? r.json() : null))
			.catch(() => null);
	}
	return manifest;
}

function pick<T>(list: T[] | null | undefined): T | null {
	return list && list.length ? list[Math.floor(Math.random() * list.length)] : null;
}

// null without the manifest
export async function randomShot(): Promise<Shot | null> {
	const m = await load();
	const shots = m && m.shots;
	const envs = shots ? Object.keys(shots).filter(k => shots[k].length) : [];
	const env = pick(envs);
	const shot = env && pick(shots![env]);
	return shot ? {env: env!, ...shot} : null;
}

export async function shotFor(env: string): Promise<Shot | null> {
	const m = await load();
	const shot = m && m.shots && pick(m.shots[env]);
	return shot ? {env, ...shot} : null;
}

// `layer` shows `shot` once the browser decoded it; false when it failed or another picture replaced it meanwhile.
export function showShot(layer: ShotLayer, shot: Shot): Promise<boolean> {
	const wide = Math.max(window.innerWidth, window.innerHeight) * Math.min(2, window.devicePixelRatio || 1) > 1100;
	const src = BASE + (wide ? shot.large : shot.small);
	if (layer.src === src) {
		layer.shown = true;
		return Promise.resolve(true);
	}
	layer.wanted = src;
	return new Promise(resolve => {
		const next = new Image();
		next.decoding = 'async';
		next.fetchPriority = 'low';
		next.onload = () => {
			if (layer.wanted !== src) return resolve(false);
			layer.src = src;
			layer.env = shot.env;
			layer.shown = true;
			resolve(true);
		};
		next.onerror = () => resolve(false);
		next.src = src;
	});
}
