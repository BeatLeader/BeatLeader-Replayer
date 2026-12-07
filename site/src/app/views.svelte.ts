// The page modules' view states made reactive for the islands that draw them, and the components main.ts mounts on
// demand. The modules themselves stay plain TypeScript (their tests run them in Node with plain objects).
import {mount} from 'svelte';
import ICON_PATHS from '../../../shared/icons.json' with {type: 'json'};
import MapSettingsBannerView from '../islands/panel/MapSettingsBanner.svelte';
import CinemaLayer from '../islands/stage/CinemaLayer.svelte';
import SideViewButtons from '../islands/stage/SideViewButtons.svelte';
import type {Cinema} from './cinema.ts';
import type {MapSettings} from './map-settings.ts';
import type {ViewerSettings} from './viewer.ts';

// A view state the islands follow: each change of it shows.
export function reactive<T extends object>(value: T): T {
	const state = $state(value);
	return state;
}

// a map's settings request's banner, between the settings panel's header and its tabs
export function mountMapSettingsBanner(settings: MapSettings) {
	const host = document.getElementById('settingsContainer');
	if (host) mount(MapSettingsBannerView, {target: host, anchor: host.querySelector('.tab-container') ?? undefined, props: {settings, icons: ICON_PATHS}});
}

// Cinema's hidden video holder and its notice, on the scene
export function mountCinemaLayer(stage: HTMLElement, cinema: Cinema) {
	mount(CinemaLayer, {target: stage, props: {cinema}});
}

// the side views' fullscreen buttons, on the scene after the HUD layer
export function mountSideViews(stage: HTMLElement, viewer: ViewerSettings) {
	mount(SideViewButtons, {target: stage, anchor: document.getElementById('hudLayer')?.nextSibling ?? undefined, props: {viewer}});
}
