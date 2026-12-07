// The player's 2D controls: the bottom bar (play, time, chips, speed and volume popovers, settings, first person,
// fullscreen), the top left corner, the settings panel's opening (its tabs and panes are its island's), the context
// menu, the hotkeys and their help, notifications, the wheel seek, the mistakes slow-mo and the controls hiding.
// update() runs every animation frame but changes the state only every 100 ms; layout is read only on resize and
// pointer events.
import {flushSync} from 'svelte';
import type {IconPaths} from '#lib/icons.ts';
import {fullscreenWay, homeScreenHint, type FullscreenWay} from '../../app/fullscreen.ts';
import {leaderboardId} from '../../app/leaderboard.ts';
import {getApiUrl, net} from '../../app/net.ts';
import {beatsShown, centerLayout, formatBeat} from '../../app/map-view.ts';
import {applyMotion, followMotion} from '../../app/motion.ts';
import {setupControls} from '#lib/select-menu.svelte.ts';
import {fillRanges} from '../../app/range-fill.ts';
import {LazySettingsPanel} from '../panel/lazy.ts';
import type {SettingsStore} from '../panel/settings-panel.svelte.ts';
import {IntroSkip, RandomReplay} from '../../app/extras.ts';
import * as engine from '../../app/pkg/bsr_web.js';
import * as boot from '../../app/boot-pkg.ts';
import {Info, type ChipId} from './info.svelte.ts';
import {mountChrome} from './mount.ts';
import {HotkeyHelp, HotkeyNotification} from './notices.svelte.ts';
import {bindPanelControls} from './panel-controls.svelte.ts';
import {Speed, type ReplaySpeedInfo} from './speed.svelte.ts';
import {Timeline} from './timeline.svelte.ts';
import type {ChromeRules, ChromeSettings, NoteLink} from './types.ts';
import {ChromeView, type PopoverId} from './view.svelte.ts';
import {Volume} from './volume.svelte.ts';

// src/app/pkg's Player, as the chrome uses it
export interface ChromePlayer {
	replay_status(): string;
	timeline(): string;
	time_to_beat(t: number): number;
	beat_to_time(beat: number): number;
	object_span(): Float32Array;
}

export interface UiActions {
	loaded(): boolean;
	playing(): boolean;
	finished(): boolean;
	togglePlay(): void;
	restart(): void;
	seek(t: number): void;
	currentTime(): number;
	duration(): number;
	setSpeed(rate: number): void;
	setVolume(v: number): void;
	openFiles(files: File[]): void;
	copyUrl(withTime: boolean, withCamera: boolean): string;
	openInApp(): void;
	previous(): void;
	next(): void;
	// the random replay at the end
	openScore(id: string, countWatch: boolean): void;
	randomLoaded(): boolean;
	playlistActive(): boolean;
	// the bar's way back to the map preview a replay was opened from
	backToPreview(): void;
	// the Home button (the start page in place)
	home(event: MouseEvent): void;
}

const CHROME_RULES: ChromeRules = engine;
// KeyboardEvent.keyCode as the hotkeys' keys (Space: its `key`, ' ')
const KEY_NAMES: Record<number, string> = {75: 'K', 70: 'F', 39: 'ArrowRight', 76: 'L', 37: 'ArrowLeft', 74: 'J', 190: 'Period', 188: 'Comma', 189: 'Minus', 173: 'Minus', 187: 'Equal', 61: 'Equal', 85: 'U', 79: 'O', 38: 'ArrowUp', 40: 'ArrowDown', 77: 'M', 72: 'H'};
const MENU_MARGIN = 4;
// the popover hosts the chrome draws itself
const OWN_POPOVERS = new Set(['speedControl', 'volumeControl', 'mapLeaderboard']);

export class Ui extends ChromeView {
	readonly player: ChromePlayer;
	readonly settings: ChromeSettings;
	readonly actions: UiActions;
	readonly introSkip: IntroSkip;
	readonly random: RandomReplay;
	readonly notification: HotkeyNotification;
	readonly help: HotkeyHelp;
	readonly settingsPanel: LazySettingsPanel;
	readonly notify: (text: string, icon: string, link?: NoteLink | null, note?: string) => void;
	// the context menu's "Add to playlist" (src/islands/playlist/lazy.ts)
	playlistMenu: {available(): boolean; open(): void} | null = null;
	// the map view's steps take the wheel over the scene first (true: taken)
	sceneWheel: ((e: WheelEvent) => boolean) | null = null;
	// the overlay's collapsed mode keeps the bar shown
	keepShown = false;
	// called right before entering fullscreen (the overlay expands its mini view first); the function it returns undoes
	// that when the browser refuses
	beforeFullscreen: (() => (() => void) | null) | null = null;
	readonly fullscreenKind: 'api' | 'webkit' | 'page';

	#duration = 0;
	#lastWrite = 0;
	#timelineData: engine.TimelineGraphData | null = null;
	#timelineKey: string | null = null;
	#timelineCheckedAt = 0;
	#userActive = true;
	#manualHidden = false;
	#shown: boolean | undefined;
	#detailsMini = false;
	#detailsNarrow: MediaQueryList | null = null;
	#pageFullscreen = false;
	#fullscreenListeners: ((on: boolean) => void)[] = [];
	#panelListeners: (() => void)[] = [];
	readonly #fullscreenWay: FullscreenWay;

	constructor(player: ChromePlayer, settings: ChromeSettings & SettingsStore, actions: UiActions, icons: IconPaths) {
		// the timeline's actions reach this chrome once it is made
		let ui!: Ui;
		const timelineActions = {
			loaded: () => actions.loaded(),
			duration: () => actions.duration(),
			currentTime: () => actions.currentTime(),
			seek: (t: number) => ui.seek(t),
			speed: () => ui.speed.base,
			beats: () => ui.showsBeats(),
			timeToBeat: (t: number) => player.time_to_beat(t),
		};
		super(icons, {
			speed: new Speed(settings, {setSpeed: rate => actions.setSpeed(rate), currentTime: () => actions.currentTime()}, new engine.SpeedState()),
			volume: new Volume(settings, v => actions.setVolume(v), boot),
			timeline: new Timeline(settings, timelineActions, CHROME_RULES),
			info: new Info({net, apiUrl: getApiUrl, leaderboardId}, CHROME_RULES),
		});
		ui = this;
		this.player = player;
		this.settings = settings;
		this.actions = actions;
		this.notification = new HotkeyNotification(() => this.emitPanels());
		// a note goes at the first tap or click anywhere
		document.addEventListener('pointerdown', () => this.notification.noted && this.notification.hide(), true);
		this.notify = (text, icon, link, note) => this.notification.show(text, icon, link, note);
		this.help = new HotkeyHelp(
			() => this.notify('Help Guide', 'keyboard'),
			() => this.emitPanels(),
		);
		this.introSkip = new IntroSkip(player, settings, {seek: t => actions.seek(t), currentTime: () => actions.currentTime(), playing: () => actions.playing(), duration: () => actions.duration()}, this.notify, this.introView);
		this.random = new RandomReplay(
			settings,
			{openScore: (id, countWatch) => actions.openScore(id, countWatch), loaded: () => actions.randomLoaded(), currentTime: () => actions.currentTime(), duration: () => actions.duration(), playlistActive: () => actions.playlistActive()},
			this.randomView,
		);
		const panelHost = document.querySelector('#settingsContainer .tab-container')!;
		this.settingsPanel = new LazySettingsPanel(panelHost, settings, icons);
		this.#fullscreenWay = fullscreenWay(document, document.body);
		this.fullscreenKind = this.#fullscreenWay.kind;

		mountChrome(this);
		bindPanelControls(panelHost, settings, this.speed, this.volume, {
			openFiles: files => actions.openFiles(files),
			openInApp: () => actions.openInApp(),
			modeChanged: () => this.emitPanels(),
		});
		this.#setupPanels();
		this.#setupDetails();
		this.#setupTimePlace();
		this.#setupFullscreen();
		this.#setupContextMenu();
		this.#setupHotkeys();
		this.#setupWheelSeek();
		this.#setupActivity();
		// the markup's ranges; later changes fill themselves
		fillRanges();
		followMotion(() => settings.get('uiAnimations'));
		settings.onChange((s, key) => (key === null || key === 'uiAnimations') && applyMotion(settings.get('uiAnimations')));
		settings.onChange((s, key) => {
			if (key === null || /^(autoSpeedControls|speedSlow|offsetSlow|slowOn)/.test(key)) this.speed.computeMissWindows(this.#timelineData);
			if (key === null || /Markers$/.test(key)) this.timeline.drawMarkers();
		});
		this.speed.set(this.speed.base);
	}

	override previous(): void {
		this.actions.previous();
	}

	override next(): void {
		this.actions.next();
	}

	override home(event: MouseEvent): void {
		this.actions.home(event);
	}

	override backToPreview(): void {
		this.actions.backToPreview();
	}

	override skipIntro(): void {
		this.introSkip.skip();
	}

	override randomReroll(): void {
		this.random.reroll();
	}

	override randomCancel(): void {
		this.random.cancel();
	}

	// a plain left click plays it now; a modified one opens the link's own way
	override randomPlayNow(event: MouseEvent): boolean {
		if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return false;
		return this.random.playNow();
	}

	override toggleOverlay(): void {
		this.overlay?.toggleCollapsed();
	}

	override closeOverlay(): void {
		this.overlay?.closeRequest();
	}

	// The bar's pill, so a forgotten object switch is seen whenever the bar shows. `all`: every kind is hidden.
	setHiddenObjects(names: string[], zen: boolean, all = false): void {
		this.hiddenNames = [...names];
		this.hiddenZen = !!zen;
		this.hiddenAll = all;
	}

	// the pill: a click opens their settings
	override openHiddenSettings(): void {
		const names = this.hiddenNames;
		this.openSettings(this.hiddenZen && !names.length ? 'mapview' : 'player').then(() => names.length && document.getElementById('objectsSection')?.scrollIntoView({block: 'start'}));
	}

	loaded(): void {
		this.challengeLoaded = true;
		this.emitPanels();
	}

	reset(): void {
		this.timeline.reset();
		this.#timelineData = null;
		this.#timelineKey = null;
		this.#timelineCheckedAt = 0;
		this.speed.reset();
		this.progress = engine.format_seconds(0, false);
		this.total = '-:--';
		this.beat = '';
	}

	// Without ?speed: the replay's own speed (info.speed, else its SS / FS / SF modifier's, marked among the presets).
	setReplaySpeed(info: ReplaySpeedInfo, fromUrl: boolean): void {
		this.speed.setReplaySpeed(info, fromUrl);
	}

	speedHandler(value: number | string): void {
		this.speed.set(value);
	}

	get baseSpeed(): number {
		return this.speed.base;
	}

	override togglePlayback(): void {
		if (this.actions.finished()) this.actions.restart();
		else this.actions.togglePlay();
	}

	seek(time: number): void {
		this.actions.seek(time);
		this.timeline.setProgress(time, this.actions.duration());
	}

	// While frames stream the timeline is rebuilt as they arrive, every 2 s at most.
	#refreshTimeline(now: number, force = false) {
		if (!this.actions.loaded() || !(this.#duration > 0)) return;
		if (!force && this.#timelineCheckedAt && now - this.#timelineCheckedAt < 2000) return;
		this.#timelineCheckedAt = now;
		const status = JSON.parse(this.player.replay_status());
		const key = `${status.framesReceived}|${this.#duration}`;
		if (key === this.#timelineKey && !force) return;
		this.#timelineKey = key;
		const data = engine.TimelineGraphData.parse(this.player.timeline());
		if (!data) return;
		this.#timelineData = data;
		this.timeline.setData(data);
		this.speed.computeMissWindows(data);
	}

	// The bar stays shown while one is open.
	openPanels(): Element[] {
		const open: Element[] = [];
		const container = document.getElementById('settingsContainer')!;
		if (container.classList.contains('settingsActive')) open.push(container);
		document.querySelectorAll('.popoverHost.open > .popover').forEach(p => open.push(p));
		document.querySelectorAll('.chip.open > .card, .chip:hover > .card, .chip:focus-within > .card').forEach(c => !open.includes(c) && open.push(c));
		if (this.menuOpen) open.push(this.els.menu);
		// the "Add to playlist" dialog; its backdrop is no region: the page under it stays the host's
		if (document.getElementById('playlistPicker')!.classList.contains('open')) open.push(document.getElementById('playlistPickerDialog')!);
		const picker = document.getElementById('previewPicker');
		if (picker && !picker.hidden) open.push(picker);
		return open;
	}

	// The open panels and those still playing their exit transition, so a closing panel keeps its overlay region until
	// it is gone.
	shownPanels(): HTMLElement[] {
		const all = [document.getElementById('settingsContainer')!, ...document.querySelectorAll<HTMLElement>('.popover'), ...document.querySelectorAll<HTMLElement>('.card'), this.els.menu, ...document.querySelectorAll<HTMLElement>('.previewPicker, .liveCard')];
		const shown = all.filter(el => el.getClientRects().length > 0);
		if (document.getElementById('playlistPicker')!.classList.contains('open')) shown.push(document.getElementById('playlistPickerDialog')!);
		return shown;
	}

	// listeners of the panels' open state (the overlay reports the open ones as regions)
	onPanels(fn: () => void): void {
		this.#panelListeners.push(fn);
	}

	override emitPanels(): void {
		this.#panelListeners.forEach(fn => fn());
	}

	#setSettingsOpen(on: boolean) {
		this.settingsOpen = on;
		document.getElementById('settingsContainer')!.classList.toggle('settingsActive', on);
	}

	// `except`: the panel staying open (an id, or 'settings')
	closePanels(except?: string): void {
		if (except !== 'settings') this.#setSettingsOpen(false);
		if (this.popover && this.popover !== except) this.popover = null;
		if (this.openChip && this.openChip !== except) this.openChip = null;
		// the map view's own popovers
		document.querySelectorAll('.popoverHost.open').forEach(p => p.id !== except && !OWN_POPOVERS.has(p.id) && p.classList.remove('open'));
		if (this.leaderboard && except !== 'mapLeaderboard') this.leaderboard.toggle(false);
		this.emitPanels();
	}

	override togglePopover(id: PopoverId): void {
		const on = this.popover !== id;
		this.closePanels(id);
		this.popover = on ? id : null;
		this.emitPanels();
	}

	// a tap on a chip on touch: its card toggles
	override toggleChip(id: ChipId): void {
		const on = this.openChip !== id;
		this.closePanels(id);
		this.openChip = on ? id : null;
		this.emitPanels();
	}

	// The panel opens once its island is in (loaded at the first opening).
	override toggleSettings(open?: boolean): void {
		if (!this.settingsPanel.page) {
			this.settingsPanel.load().then(() => this.toggleSettings(open));
			return;
		}
		const on = open === undefined ? !this.settingsOpen : open;
		this.closePanels('settings');
		this.#setSettingsOpen(on);
		if (on) this.settingsPanel.opened();
		this.emitPanels();
	}

	// Opens the panel at `tab`; resolves once it shows.
	openSettings(tab: string): Promise<void> {
		return this.settingsPanel.load().then(() => {
			this.toggleSettings(true);
			this.showTab(tab);
		});
	}

	showTab(name: string): void {
		this.settingsPanel.showTab(name);
	}

	setCinemaMap(on: boolean): void {
		this.settingsPanel.showLoadTab('cinema', on);
	}

	// the played difficulty requires or suggests Chroma
	setChromaMap(on: boolean): void {
		this.settingsPanel.showLoadTab('chroma', on);
	}

	setMapViewTab(on: boolean): void {
		this.settingsPanel.showLoadTab('mapview', on);
	}

	setAppLinks(on: boolean): void {
		this.appLinks = on;
	}

	showBackToPreview(on: boolean): void {
		this.backToPreviewShown = on;
	}

	#setupPanels() {
		// a click elsewhere closes the open panels
		document.addEventListener('click', e => {
			const target = e.target as Element;
			if (this.menuOpen && !target.closest('#ctxMenu')) {
				this.menuOpen = false;
				this.emitPanels();
			}
			// the path at dispatch: a click whose target its own handler re-rendered away is still inside its panel
			if (e.composedPath().some(n => n instanceof Element && n.matches('#settingsContainer, #settingsButton, .popoverHost, .chip'))) return;
			if (this.#anyPanelOpen()) this.closePanels();
		});
		document.addEventListener('keydown', e => {
			if (e.keyCode === 27 && this.#anyPanelOpen()) this.closePanels();
		});
		document.getElementById('settingsClose')!.addEventListener('click', () => this.toggleSettings(false));
		setupControls();
	}

	#anyPanelOpen(): boolean {
		return this.settingsOpen || !!this.popover || !!this.openChip || !!document.querySelector('.popoverHost.open, .chip.open');
	}

	// On a narrow screen the song and player chips sit in the top left corner beside Home and free the bar; their cards
	// read the corner's bottom edge from --corner-bottom (kept by a ResizeObserver: no layout read per frame).
	#setupDetails() {
		const corner = this.els.corner;
		const root = document.documentElement;
		// the layout box: the hidden corner's 6 px lift is a transform
		const keep = () => root.style.setProperty('--corner-bottom', corner.offsetTop + corner.offsetHeight + 'px');
		if (typeof ResizeObserver === 'function') new ResizeObserver(keep).observe(corner);
		window.addEventListener('resize', keep);
		this.#detailsNarrow = typeof window.matchMedia === 'function' ? window.matchMedia('(max-width: 520px)') : null;
		this.#detailsNarrow?.addEventListener('change', () => this.placeDetails());
		this.placeDetails();
		keep();
	}

	// `mini`: whether the overlay's mini view shows; its chips are always in the bar (the corner would sit over the host's
	// page, outside the player's regions). Without it the last state stays.
	placeDetails(mini?: boolean): void {
		if (typeof mini === 'boolean') this.#detailsMini = mini;
		const inBar = this.#detailsMini || !(this.#detailsNarrow && this.#detailsNarrow.matches);
		if (inBar === this.chipsInBar) return;
		this.chipsInBar = inBar;
		flushSync();
		this.emitPanels();
	}

	// barCenterTime: #barMid moves out of #barLeft into the row's centre while the sides fit beside it. Widths are read
	// when something resizes, never per frame.
	#setupTimePlace() {
		const place = () => this.placeTime();
		if (typeof ResizeObserver === 'function') {
			const ro = new ResizeObserver(place);
			[this.els.barRow, this.els.barMid, this.els.barRight].forEach(el => ro.observe(el));
		}
		window.addEventListener('resize', place);
		this.settings.onChange((s, key) => (key === null || key === 'barCenterTime') && place());
		place();
	}

	placeTime(): void {
		const {barRow, barLeft, barMid, barRight, infoChips} = this.els;
		// the left group's least width: a chip that shrinks keeps an icon's 48 px
		const shown = (el: Element) => el.getClientRects().length > 0;
		const buttons = [...barLeft.children].filter((el): el is HTMLElement => el.classList.contains('barButton') && shown(el));
		const chips = [...infoChips.children].filter((el): el is HTMLElement => shown(el));
		const left = buttons.reduce((w, el) => w + el.offsetWidth + 4, 0) + chips.reduce((w, el) => w + (getComputedStyle(el).flexShrink === '0' ? el.offsetWidth : Math.min(el.offsetWidth, 48)) + 6, 0);
		const on = centerLayout(!!this.settings.get('barCenterTime'), {row: barRow.clientWidth, mid: barMid.offsetWidth, right: barRight.offsetWidth, left});
		if (on === this.timeCentered) return;
		this.timeCentered = on;
		this.emitPanels();
	}

	// A map preview, or a replay opened in the map view.
	setMapView(on: boolean): void {
		this.mapView = !!on;
		// the map view's chips and tools come and go: place the time once they are laid out
		requestAnimationFrame(() => this.placeTime());
	}

	showsBeats(): boolean {
		return beatsShown(this.settings.get('beatTime'), this.mapView);
	}

	// The browser's fullscreen where it has one, else the page's own: its controls hide while idle, paused or not, and a
	// tap brings them back.
	#setupFullscreen() {
		const way = this.#fullscreenWay;
		const hint = homeScreenHint(navigator as Navigator & {standalone?: boolean}, typeof matchMedia === 'function' ? q => matchMedia(q) : null);
		let hinted = false;
		this.#markFullscreen = () => {
			const on = this.inFullscreen();
			this.fullscreen = on;
			document.documentElement.classList.toggle('pageFullscreen', this.#pageFullscreen);
			this.#fullscreenListeners.forEach(fn => fn(on));
		};
		this.#hintFullscreen = () => {
			if (!hint || hinted) return;
			hinted = true;
			this.notify('Controls hide until you tap', 'expand', null, 'Safari on iPhone can’t go fullscreen: for the whole screen, Share → Add to Home Screen.');
		};
		if (way.events) document.addEventListener(way.events.change, () => this.#markFullscreen());
		// Esc ends the page's own fullscreen as the browser's ends its own
		document.addEventListener('keydown', e => e.key === 'Escape' && this.#pageFullscreen && this.setPageFullscreen(false));
	}

	#markFullscreen = () => {};
	#hintFullscreen = () => {};

	inFullscreen(): boolean {
		return !!this.#fullscreenWay.element() || this.#pageFullscreen;
	}

	fullscreenElement(): Element | null {
		return this.#fullscreenWay.element();
	}

	setPageFullscreen(on: boolean): void {
		if (this.#pageFullscreen === !!on) return;
		this.#pageFullscreen = !!on;
		this.#markFullscreen();
		this.updateShowControls();
		if (on) this.#hintFullscreen();
	}

	exitFullscreen(): void {
		if (this.#fullscreenWay.element()) this.#fullscreenWay.exit().catch(() => {});
		else this.setPageFullscreen(false);
	}

	override toggleFullscreen(): void {
		if (this.inFullscreen()) return this.exitFullscreen();
		const undo = this.beforeFullscreen ? this.beforeFullscreen() : null;
		if (this.#fullscreenWay.kind === 'page') this.setPageFullscreen(true);
		else this.#fullscreenWay.request().catch(() => undo && undo());
	}

	onFullscreenChange(fn: (on: boolean) => void): void {
		this.#fullscreenListeners.push(fn);
	}

	#setupContextMenu() {
		document.getElementById('view')!.addEventListener('contextmenu', e => {
			e.preventDefault();
			this.addToPlaylistShown = !!this.playlistMenu?.available();
			this.menuOpen = true;
			flushSync();
			const menu = this.els.menu;
			const w = menu.offsetWidth;
			const h = menu.offsetHeight;
			this.menuX = Math.max(MENU_MARGIN, Math.min(window.innerWidth - w - MENU_MARGIN, e.clientX - 10));
			this.menuY = Math.max(MENU_MARGIN, Math.min(window.innerHeight - h - MENU_MARGIN, e.clientY - 10));
			flushSync();
			this.emitPanels();
		});
		// "Add to playlist" swaps the menu for its dialog: the overlay's regions follow both
		new MutationObserver(() => this.emitPanels()).observe(document.getElementById('playlistPicker')!, {attributes: true, attributeFilter: ['class']});
	}

	override copyLink(withTime: boolean, withCamera: boolean): void {
		const text = this.actions.copyUrl(withTime, withCamera);
		if (navigator.clipboard) navigator.clipboard.writeText(text).catch(() => {});
		this.notify('Link copied', 'link');
	}

	override menuOpenInApp(): void {
		this.menuOpen = false;
		this.emitPanels();
		this.actions.openInApp();
	}

	// the menu gives way to the "Add to playlist" dialog
	override menuAddToPlaylist(): void {
		this.menuOpen = false;
		this.emitPanels();
		this.playlistMenu?.open();
	}

	// The wheel over the scene seeks as over the timeline; Ctrl / Cmd + wheel stays the browser's zoom, and the overlay's
	// collapsed mini view leaves the wheel to the host page. `sceneWheel` (the map view's steps) takes it first.
	#setupWheelSeek() {
		document.getElementById('view')!.addEventListener(
			'wheel',
			e => {
				if (this.sceneWheel && this.sceneWheel(e)) return;
				if (!this.settings.get('wheelSeek') || e.ctrlKey || e.metaKey || !this.actions.loaded()) return;
				if (document.documentElement.classList.contains('collapsed')) return;
				if (!e.deltaY && !(e.shiftKey && e.deltaX)) return;
				e.preventDefault();
				const d = this.actions.duration();
				this.seek(Math.max(0, Math.min(d > 0 ? d : Infinity, engine.wheel_seek_time(this.actions.currentTime(), e.deltaY, e.deltaX, e.shiftKey, this.speed.base))));
			},
			{passive: false},
		);
	}

	// The keys' actions are crates/bsr-shell-play's hotkeys; the I key is IntroSkip's (src/app/extras.ts).
	#setupHotkeys() {
		const typing = (e: KeyboardEvent) => e.target instanceof HTMLInputElement && e.target.type === 'text';
		const notice = (n: engine.HotkeyNotice) => {
			this.notify(n.text, n.icon);
			n.free();
		};
		document.addEventListener('keydown', e => {
			if (typing(e)) return;
			const name = e.key === ' ' ? 'Space' : KEY_NAMES[e.keyCode];
			const action = name ? engine.hotkey(name, e.shiftKey, e.ctrlKey) : undefined;
			if (!action) return;
			const a = this.actions;
			const {kind, forward, fine, needs_load} = action;
			action.free();
			if (needs_load && !a.loaded()) return;
			switch (kind) {
				case engine.HotkeyKind.TogglePlay:
					if (e.key === ' ') e.preventDefault();
					this.togglePlayback();
					break;
				case engine.HotkeyKind.Fullscreen:
					notice(engine.hotkey_fullscreen_notice(this.inFullscreen()));
					this.toggleFullscreen();
					break;
				case engine.HotkeyKind.Seek: {
					const step = engine.hotkey_seek_step(this.speed.base, this.settings.num(fine ? 'skipSecondsShift' : 'skipSeconds'));
					this.seek(forward ? a.currentTime() + step : Math.max(0, a.currentTime() - step));
					break;
				}
				case engine.HotkeyKind.Beat:
					// a beat (shift: 0.1 beat) through the map's BPM changes
					this.seek(Math.max(0, this.player.beat_to_time(this.player.time_to_beat(a.currentTime()) + engine.hotkey_beat_step(forward, fine))));
					notice(engine.hotkey_beat_notice(forward, fine));
					break;
				case engine.HotkeyKind.Speed: {
					const speed = engine.hotkey_speed(this.speed.base, forward, fine);
					this.speed.set(speed);
					notice(engine.hotkey_speed_notice(speed));
					break;
				}
				case engine.HotkeyKind.SlowMo:
					this.settings.set('autoSpeedControls', !this.settings.get('autoSpeedControls'));
					notice(engine.hotkey_slow_mo_notice(!!this.settings.get('autoSpeedControls')));
					break;
				case engine.HotkeyKind.Loop:
					this.settings.set('loopReplays', !this.settings.get('loopReplays'));
					notice(engine.hotkey_loop_notice(!!this.settings.get('loopReplays')));
					break;
				case engine.HotkeyKind.Volume:
					// the master
					e.preventDefault();
					notice(engine.hotkey_volume_notice(this.volume.step(forward, fine), forward));
					break;
				case engine.HotkeyKind.Mute:
					notice(engine.hotkey_mute_notice(this.volume.toggleMute()));
					break;
				case engine.HotkeyKind.Controls:
					this.#manualHidden = !this.#manualHidden;
					notice(engine.hotkey_controls_notice(this.#manualHidden));
					this.updateShowControls();
					break;
			}
		});
	}

	// The user is active while the pointer moved in the last 3 s, is over the bar or a panel, or a panel is open.
	#setupActivity() {
		let activity = true;
		let over = false;
		let timeout: ReturnType<typeof setTimeout> | undefined;
		for (const e of ['mousemove', 'touchstart', 'touchmove', 'pointerdown']) document.addEventListener(e, () => (activity = true), {passive: true});
		// a mouse only: a tap's compatibility mouseenter on a touch screen has no mouseleave until the next tap elsewhere
		for (const el of [this.els.controls, document.getElementById('playlistPanel')!, document.getElementById('settingsContainer')!, this.els.details]) {
			el.addEventListener('pointerenter', e => e.pointerType === 'mouse' && (over = true));
			el.addEventListener('pointerleave', e => e.pointerType === 'mouse' && (over = false));
		}
		// the controls stay while a note shows (it never sits over the bare scene); its end counts as activity
		const noteUp = () => this.notification.showing && this.notification.noted;
		setInterval(() => {
			if (over || this.openPanels().length || noteUp()) {
				if (noteUp()) activity = true;
				this.#setActive(true);
				return;
			}
			if (!activity) return;
			activity = false;
			this.#setActive(true);
			clearTimeout(timeout);
			timeout = setTimeout(() => !activity && !over && !noteUp() && this.#setActive(false), 3000);
		}, 250);
	}

	#setActive(active: boolean) {
		if (active === this.#userActive) return;
		this.#userActive = active;
		this.updateShowControls();
	}

	// The page's own fullscreen hides the controls while idle, paused too.
	updateShowControls(): void {
		const show = this.keepShown || (this.#manualHidden ? false : this.#userActive || (!this.actions.playing() && !this.#pageFullscreen));
		// a note never stays over the scene without the controls
		if (!show && this.notification.noted) this.notification.hide();
		if (show !== this.#shown) {
			this.#shown = show;
			document.body.classList.toggle('showControls', show);
			this.emitPanels();
		}
	}

	// Per frame. `buffered`: the playable prefix while files stream, {fraction, title}, or null.
	update(t: number, {duration, playing, buffered}: {duration: number; playing: boolean; buffered: {fraction: number; title: string} | null}): void {
		const now = performance.now();
		this.#duration = duration || 0;
		if (playing !== this.playing) {
			this.playing = playing;
			this.updateShowControls();
		}
		if (now - this.#lastWrite < 100) return;
		this.#lastWrite = now;
		this.progress = engine.format_seconds(t, false);
		this.total = engine.format_duration(this.#duration);
		this.beat = this.actions.loaded() && this.showsBeats() ? formatBeat(this.player.time_to_beat(t)) : '';
		this.timeline.setProgress(t, this.#duration);
		this.timeline.setBuffered(buffered ? buffered.fraction : null, buffered ? buffered.title : '');
		this.#refreshTimeline(now);
		if (this.actions.loaded()) this.speed.update(t);
	}
}
