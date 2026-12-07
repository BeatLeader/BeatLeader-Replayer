// The loading screen's picture (#loadBg, on the scene under the HUD layer), shown from a load's start until its first
// frame: a random environment's picture, then a crossfade to the map's own environment once known. Its requests start a
// moment after the load's so the score, replay and map requests go first.
import {mount} from 'svelte';
import {randomShot, shotFor, showShot, type Shot, type ShotLayer} from '../../app/env-shots.ts';
import LoadingBackgroundView from './LoadingBackground.svelte';

const LOAD_DELAY_MS = 300;

export class LoadingBackground {
	on = $state(false);
	// two pictures crossfading: the front one shown, the other decoding the next
	layers = $state<ShotLayer[]>([{shown: false}, {shown: false}]);
	#front = 0;
	#token = 0;
	#env: string | null = null;

	constructor(stage: HTMLElement, before: Element | null) {
		mount(LoadingBackgroundView, {target: stage, anchor: before ?? undefined, props: {background: this}});
	}

	show(on: boolean) {
		const token = ++this.#token;
		this.on = !!on;
		if (!on) return;
		this.#env = null;
		setTimeout(() => {
			if (token !== this.#token || this.#env) return;
			randomShot().then(shot => token === this.#token && !this.#env && shot && this.#place(shot));
		}, LOAD_DELAY_MS);
	}

	environment(env: string) {
		if (!this.on || this.#env === env) return;
		this.#env = env;
		const token = this.#token;
		shotFor(env).then(shot => token === this.#token && shot && this.#place(shot));
	}

	#place(shot: Shot) {
		const back = this.layers[1 - this.#front];
		back.shown = false;
		showShot(back, shot).then(ok => {
			if (!ok) return;
			this.layers[this.#front].shown = false;
			this.#front = 1 - this.#front;
		});
	}
}
