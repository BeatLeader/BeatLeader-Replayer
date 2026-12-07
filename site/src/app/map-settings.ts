// A map's settings request (Heck's SettingsSetter: the difficulty's `_settings`) as a layer over the user's settings
// that the stored config never keeps. "Map settings overrides" applies or ignores requests (./viewer.ts runs the
// setting); the panel's banner reverts or applies the playing load's request. Settings a Vivify map's own content
// controls are marked and locked (the trail type only annotated: None still hides every trail). The rules are
// crates/bsr-shell-play's mapsettings in the engine package (the banner's texts too, over the settings panel's rows);
// the banner is the panel's (MapSettingsBanner.svelte).
import PANEL from '../../../shared/settings-panel.json' with {type: 'json'};
import type {Mark} from '../islands/panel/settings-panel.svelte.ts';
import {asIs, type Reactive} from './customlevels.ts';
import {MapSettingsBanner, map_settings_request, map_settings_vivify_marks} from './pkg/bsr_web.js';
import {VOLUME_KEYS, type VolumeKey} from './volume.ts';

export interface BannerLine {
	label: string;
	value: string;
	title: string;
	// 'same': as yours; 'skipped': not applied
	kind: '' | 'same' | 'skipped';
}

// The settings panel's banner: Revert / Apply and the details' lines.
export interface Banner {
	shown: boolean;
	applied: boolean;
	// Revert / Apply: a request is there
	toggleShown: boolean;
	title: string;
	detail: string;
	lines: BannerLine[];
}

interface Request {
	values: Record<string, unknown>;
	sources: Record<string, string>;
	// [label, value, reason]: what does not apply
	lines: [string, string, string][];
	invalid: {path: string; value: unknown}[];
}

// settings.ts's store with its map layer
export interface LayeredSettings {
	map: {values: Record<string, unknown>; sources: Record<string, string>; applied: boolean} | null;
	get(key: string): unknown;
	userValue(key: string): unknown;
	setMap(request: Request | null, applied: boolean): unknown;
	applyMap(on: boolean): unknown;
	onLayers(listener: () => void): void;
}

export interface MapSettingsPlayer {
	map_settings(): string;
	vivify_controlled(): string;
}

// The settings panel (../islands/panel/lazy.ts) as the request tags its rows.
export interface MarkedPanel {
	setMarks(marks: Mark[]): void;
	optionText(key: string, value: string, text: string): string;
}

export type VolumeMark = Pick<Mark, 'tag' | 'title' | 'lock'>;

interface Options {
	// requests start not applied (game captures run through BeatLeader's replayer, which never shows Heck's prompt)
	gameView?: boolean;
	// no banner, no marks (the compositor's players)
	headless?: boolean;
	panel?: MarkedPanel | null;
	// the bar's volume popover: its rows a request holds
	markVolume?: (marks: Partial<Record<VolumeKey, VolumeMark>>) => void;
	reactive?: Reactive;
}

// the settings panel's rows, made at the first banner
let rows: MapSettingsBanner | null = null;
const settingRows = () => (rows ??= new MapSettingsBanner(JSON.stringify(PANEL)));

export class MapSettings {
	readonly banner: Banner;
	readonly #player: MapSettingsPlayer;
	readonly #settings: LayeredSettings;
	readonly #gameView: boolean;
	readonly #headless: boolean;
	readonly #panel: MarkedPanel | null;
	readonly #markVolume: Options['markVolume'];
	#request: Request | null = null;
	#requestKey: string | undefined;
	// [key, text, lock]; `notes` stands for every row of the Notes tab's settings
	#marks: [string, string, boolean][] = [];

	constructor(player: MapSettingsPlayer, settings: LayeredSettings, {gameView = false, headless = false, panel = null, markVolume, reactive = asIs}: Options = {}) {
		this.#player = player;
		this.#settings = settings;
		this.#gameView = gameView;
		this.#headless = headless;
		this.#panel = panel;
		this.#markVolume = markVolume;
		this.banner = reactive({shown: false, applied: false, toggleShown: false, title: '', detail: '', lines: []});
		settings.onLayers(() => this.render());
	}

	// the banner's Revert / Apply
	toggle() {
		this.#settings.applyMap(!this.#settings.map?.applied);
	}

	newLoad() {
		this.#requestKey = undefined;
	}

	// Called whenever the load's info may have changed; the same request again keeps the load's Revert / Apply.
	load() {
		let raw: unknown = null;
		try {
			raw = JSON.parse(this.#player.map_settings() || 'null');
		} catch (e) {
			console.warn('map settings', e);
		}
		const key = JSON.stringify(raw);
		if (key === this.#requestKey) return;
		this.#requestKey = key;
		const request: Request | null = JSON.parse(map_settings_request(key));
		if (request && request.invalid.length) console.warn('Map settings: values Heck cannot convert, left out:', request.invalid);
		this.#request = request;
		this.#marks = [];
		this.#settings.setMap(request, !this.#gameView && this.#settings.get('mapSettingsOverrides') !== 'ignore');
	}

	vivify() {
		let controlled = 'null';
		try {
			controlled = this.#player.vivify_controlled() || 'null';
		} catch (e) {
			console.warn('vivify controlled', e);
		}
		this.#marks = JSON.parse(map_settings_vivify_marks(controlled));
		this.render();
	}

	// the request's map layer and the user's own values of its keys, as the banner's rules take them
	#layer(map: LayeredSettings['map']): [string, string] {
		const user = map ? Object.fromEntries(Object.keys(map.values).map(k => [k, this.#settings.userValue(k)])) : {};
		return [JSON.stringify(map), JSON.stringify(user)];
	}

	readonly #optionText = (key: string, value: string, text: string): string => this.#panel?.optionText(key, value, text) ?? text;

	render() {
		const banner = this.banner;
		if (this.#headless) return;
		const map = this.#settings.map;
		const [layer, user] = this.#layer(map);
		const next: Banner = JSON.parse(settingRows().banner(layer, user, JSON.stringify(this.#request?.lines ?? []), this.#marks.length, this.#gameView, this.#optionText));
		banner.shown = next.shown;
		this.#renderRows(map);
		if (!banner.shown) return;
		banner.toggleShown = next.toggleShown;
		banner.applied = next.applied;
		banner.title = next.title;
		banner.detail = next.detail;
		banner.lines = next.lines;
	}

	// Tags (and locks) the rows an applied request holds and the Vivify content's: the settings panel's, and the bar's
	// volume popover's.
	#renderRows(map: LayeredSettings['map']) {
		const marks: Mark[] = [];
		const volume: Partial<Record<VolumeKey, VolumeMark>> = {};
		const [layer, user] = this.#layer(map);
		const held: [string, string][] = JSON.parse(settingRows().map_marks(layer, user, this.#optionText));
		for (const [k, title] of held) {
			marks.push({key: k, tag: 'map', title, lock: true});
			if ((VOLUME_KEYS as readonly string[]).includes(k)) volume[k as VolumeKey] = {tag: 'map', title, lock: true};
		}
		for (const [k, text, lock] of this.#marks) {
			if (k === 'notes') marks.push({tab: 'notes', sub: 'settings', tag: 'Vivify', title: text, lock: true});
			else marks.push({id: k, tag: 'Vivify', title: text, lock});
		}
		this.#panel?.setMarks(marks);
		this.#markVolume?.(volume);
	}
}
