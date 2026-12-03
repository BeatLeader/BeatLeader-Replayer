// Environment screenshots for the start page and the loading screen: the manifest maps each environment pack name to
// its pictures in two widths. Everything loads lazily at low priority so nothing here delays a replay load.
const BASE = 'assets/env-shots/';
let manifest = null;

function load() {
	if (!manifest) {
		manifest = fetch(BASE + 'manifest.json', {priority: 'low'})
			.then(r => (r.ok ? r.json() : null))
			.catch(() => null);
	}
	return manifest;
}

function pick(list) {
	return list && list.length ? list[Math.floor(Math.random() * list.length)] : null;
}

// {env, large, small}, null without the manifest.
export async function randomShot() {
	const m = await load();
	const envs = m && m.shots ? Object.keys(m.shots).filter(k => m.shots[k].length) : [];
	const env = pick(envs);
	const shot = env && pick(m.shots[env]);
	return shot ? {env, ...shot} : null;
}

export async function shotFor(env) {
	const m = await load();
	const shot = m && m.shots && pick(m.shots[env]);
	return shot ? {env, ...shot} : null;
}

// Shown from a load's start until its first frame: a random environment's picture, then a crossfade to the map's own
// environment once known. Its requests start a moment after the load's so the score, replay and map requests go first.
const LOAD_DELAY_MS = 300;

export class LoadingBackground {
	constructor(stage, before) {
		this.el = document.createElement('div');
		this.el.id = 'loadBg';
		this.el.setAttribute('aria-hidden', 'true');
		this.layers = [new Image(), new Image()];
		this.layers.forEach(img => {
			img.alt = '';
			this.el.appendChild(img);
		});
		this.front = 0;
		stage.insertBefore(this.el, before || null);
		this.token = 0;
		this.env = null;
	}

	show(on) {
		const token = ++this.token;
		this.el.classList.toggle('on', !!on);
		if (!on) return;
		this.env = null;
		setTimeout(() => {
			if (token !== this.token || this.env) return;
			randomShot().then(shot => token === this.token && !this.env && shot && this.place(shot));
		}, LOAD_DELAY_MS);
	}

	environment(env) {
		if (!this.el.classList.contains('on') || this.env === env) return;
		this.env = env;
		const token = this.token;
		shotFor(env).then(shot => token === this.token && shot && this.place(shot));
	}

	place(shot) {
		const back = this.layers[1 - this.front];
		back.classList.remove('shown');
		showShot(back, shot).then(ok => {
			if (!ok) return;
			this.layers[this.front].classList.remove('shown');
			this.front = 1 - this.front;
		});
	}
}

// Adds the `shown` class once decoded; resolves false when it failed or another picture replaced it meanwhile.
export function showShot(img, shot) {
	const wide = Math.max(window.innerWidth, window.innerHeight) * Math.min(2, window.devicePixelRatio || 1) > 1100;
	const src = BASE + (wide ? shot.large : shot.small);
	if (img.dataset.src === src && img.complete && img.naturalWidth) {
		img.classList.add('shown');
		return Promise.resolve(true);
	}
	img.dataset.src = src;
	return new Promise(resolve => {
		const next = new Image();
		next.decoding = 'async';
		next.fetchPriority = 'low';
		next.onload = () => {
			if (img.dataset.src !== src) return resolve(false);
			img.src = src;
			img.dataset.env = shot.env;
			img.classList.add('shown');
			resolve(true);
		};
		next.onerror = () => resolve(false);
		next.src = src;
	});
}
