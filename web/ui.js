// The player's 2D controls: the bottom bar (play, time, chips, speed and volume popovers, settings, first person,
// fullscreen), the settings panel's tabs, the context menu, the hotkeys and their help, notifications, the wheel seek,
// the mistakes slow-mo and the controls hiding.
// update() runs every animation frame but writes the DOM only every 100 ms and only what changed; layout is read only on
// resize and pointer events.

import {icon} from './icons.js';
import {Timeline, formatSeconds, wheelSeekTime} from './timeline.js';
import {setupPanel} from './panel.js';
import {fullscreenWay, homeScreenHint} from './fullscreen.js';
import {beatsShown, formatBeat, centerLayout} from './map-view.js';
import {VOLUME_KEYS, clamp01, volumeLevels, stepVolume, toggleMute, pct, volumeIcon} from './volume.js';

export {formatSeconds};

const $ = id => document.getElementById(id);

// The root's class picks ui.css's motion: motion-full, motion-soft (short fades in place of slides, scales and raises)
// or motion-none. 'system' follows prefers-reduced-motion. Applied when this module evaluates, before anything can
// animate.
const REDUCE = typeof matchMedia === 'function' ? matchMedia('(prefers-reduced-motion: reduce)') : null;
export function motionClass(setting) {
	if (setting === 'always') return 'motion-full';
	if (setting === 'never') return 'motion-none';
	return REDUCE && REDUCE.matches ? 'motion-soft' : 'motion-full';
}
function applyMotion(setting) {
	const cls = motionClass(setting);
	for (const c of ['motion-full', 'motion-soft', 'motion-none']) document.documentElement.classList.toggle(c, c === cls);
}
applyMotion(
	(() => {
		try {
			return (JSON.parse(localStorage.getItem('settings')) || {}).uiAnimations;
		} catch (e) {
			return undefined;
		}
	})()
);

// The latest notification only, 1.5 s, a 150 ms gap when one replaces another. onChange: the shown state changed.
class HotkeyNotification {
	constructor() {
		this.el = document.createElement('div');
		this.el.className = 'hotkey-notification hidden';
		this.el.innerHTML = '<div class="hotkey-icon"></div><div class="hotkey-text"></div><div class="hotkey-note"><kbd>F2</kbd> for info</div>';
		document.body.appendChild(this.el);
		this.showing = false;
		this.timeout = null;
		this.onChange = null;
	}

	// `link` ({text, href}): a link after the text, shown 8 s. `note`: a line in place of the F2 hint, shown 6 s.
	show(text, iconName, link, note) {
		const changed = () => this.onChange && this.onChange();
		const display = () => {
			this.showing = true;
			this.el.querySelector('.hotkey-icon').innerHTML = icon(iconName);
			const textEl = this.el.querySelector('.hotkey-text');
			textEl.textContent = text;
			if (link) {
				const a = document.createElement('a');
				a.href = link.href;
				a.target = '_blank';
				a.rel = 'noopener';
				a.textContent = link.text;
				textEl.append(' ', a);
			}
			const noteEl = this.el.querySelector('.hotkey-note');
			if (note) noteEl.textContent = note;
			else if (this.el.classList.contains('withNote')) noteEl.innerHTML = '<kbd>F2</kbd> for info';
			this.el.classList.toggle('withNote', !!note);
			this.noted = !!note;
			this.el.classList.toggle('withLink', !!link);
			clearTimeout(this.timeout);
			this.el.classList.remove('hidden');
			this.el.classList.add('visible');
			changed();
			this.timeout = setTimeout(() => {
				this.el.classList.remove('visible');
				this.el.classList.add('hidden');
				this.showing = false;
				this.noted = false;
				changed();
			}, link ? 8000 : note ? 6000 : 1500);
		};
		if (this.showing) {
			clearTimeout(this.timeout);
			this.el.classList.remove('visible');
			this.el.classList.add('hidden');
			changed();
			setTimeout(display, 150);
		} else {
			display();
		}
	}

	hide() {
		if (!this.showing) return;
		clearTimeout(this.timeout);
		this.el.classList.remove('visible');
		this.el.classList.add('hidden');
		this.showing = false;
		this.noted = false;
		if (this.onChange) this.onChange();
	}
}

// The F2 overlay.
const HELP_SECTIONS = [
	{
		title: 'Playback Controls',
		icon: 'play',
		hotkeys: [
			[['Space', 'K'], 'Play / Pause'],
			[['←', 'J'], 'Skip backward (hold Shift for the short step; both steps in Playback settings)'],
			[['→', 'L'], 'Skip forward (hold Shift for the short step)'],
			[[','], 'Previous beat (hold Shift for 0.1 beat)'],
			[['.'], 'Next beat (hold Shift for 0.1 beat)'],
			[['I'], 'Skip intro / outro'],
			[['Shift', 'N'], 'Next replay in the playlist'],
			[['Shift', 'P'], 'Previous replay in the playlist'],
			[['Scroll'], 'Scroll over the scene or the timeline to seek (hold Shift for fine adjust; the scene: "Mouse wheel seeks" in Playback settings)'],
			[['Ctrl', 'Scroll'], "The browser's zoom (the cameras do not use the wheel)"],
		],
	},
	{
		title: 'Map view',
		icon: 'bookmark',
		hotkeys: [
			[['Scroll'], 'Over the scene: step the song by the first seek box (beats, on its grid)'],
			[['Ctrl', 'Scroll'], 'Over the scene: step by the second seek box'],
			[['['], 'Previous bookmark'],
			[[']'], 'Next bookmark'],
		],
	},
	{
		title: 'Speed & Settings',
		icon: 'gauge-simple',
		hotkeys: [
			[['+', '='], 'Increase playback speed'],
			[['-'], 'Decrease playback speed'],
			[['U'], 'Toggle auto speed controls'],
			[['O'], 'Toggle loop replays'],
		],
	},
	{
		title: 'Audio Controls',
		icon: 'volume-up',
		hotkeys: [
			[['↑'], 'Increase volume (hold Shift for fine adjust)'],
			[['↓'], 'Decrease volume (hold Shift for fine adjust)'],
			[['M'], 'Mute / Unmute'],
		],
	},
	{
		title: 'Display Controls',
		icon: 'display',
		hotkeys: [
			[['F'], 'Toggle fullscreen'],
			[['H'], 'Show / Hide controls'],
			[['F2'], 'Show this help guide'],
		],
	},
	{
		title: 'Camera Controls',
		icon: 'video',
		hotkeys: [
			[['Shift', 'F'], 'Toggle POV / Free camera'],
			[['Shift', 'Q'], 'Move camera to left view'],
			[['Shift', 'R'], 'Move camera to center view'],
			[['Shift', 'E'], 'Move camera to right view'],
			[['W', 'A', 'S', 'D'], 'Move the free camera (X / C: down / up), drag to look'],
		],
	},
];

class HotkeyHelp {
	constructor(notify) {
		this.notify = notify;
		this.visible = false;
		const o = (this.overlay = document.createElement('div'));
		o.className = 'hotkey-help-overlay hidden';
		const sections = HELP_SECTIONS.map(
			s =>
				`<div class="hotkey-help-section"><h2>${icon(s.icon)} ${s.title}</h2><table class="hotkey-help-table">${s.hotkeys
					.map(([keys, action]) => `<tr><td class="hotkey-keys">${keys.map(k => `<kbd>${k}</kbd>`).join(' / ')}</td><td class="hotkey-action">${action}</td></tr>`)
					.join('')}</table></div>`
		).join('');
		o.innerHTML = `<div class="hotkey-help-content"><div class="hotkey-help-header"><h1>${icon('keyboard')} Keyboard Shortcuts</h1><button class="hotkey-help-close" title="Close (F2 or ESC)">${icon(
			'times'
		)}</button></div><div class="hotkey-help-sections">${sections}</div><div class="hotkey-help-footer"><p>${icon('info-circle')} Press <kbd>F2</kbd> or <kbd>ESC</kbd> to close</p></div></div>`;
		document.body.appendChild(o);
		o.querySelector('.hotkey-help-close').addEventListener('click', () => this.hide());
		o.addEventListener('click', e => e.target === o && this.hide());
		document.addEventListener('keydown', e => {
			if (e.keyCode === 113) {
				e.preventDefault();
				this.visible ? this.hide() : this.show();
			}
			if (e.keyCode === 27 && this.visible) {
				e.preventDefault();
				this.hide();
			}
		});
	}

	show() {
		this.visible = true;
		this.overlay.classList.replace('hidden', 'visible');
		this.notify('Help Guide', 'keyboard');
	}

	hide() {
		this.visible = false;
		this.overlay.classList.replace('visible', 'hidden');
		if (this.onChange) this.onChange();
	}
}

// The track's filled part up to the thumb (--fill; Firefox draws its own progress).
export function fillRange(el) {
	const min = parseFloat(el.min || 0);
	const max = parseFloat(el.max || 100);
	const v = parseFloat(el.value);
	el.style.setProperty('--fill', (((v - min) / (max - min || 1)) * 100).toFixed(2) + '%');
}

export function fillRanges(root = document) {
	root.querySelectorAll('input[type=range].settingRange').forEach(fillRange);
}

// The filled part follows every change of a range's value in one place, the input itself (its value / min / max / step
// setters, stepUp / stepDown, setAttribute and the input event), so no code path can leave it behind. Installed when
// this module evaluates, before any setting is bound.
function followRangeFills() {
	if (typeof HTMLInputElement === 'undefined') return;
	const proto = HTMLInputElement.prototype;
	const isRange = el => el.type === 'range';
	for (const name of ['value', 'valueAsNumber', 'defaultValue', 'min', 'max', 'step']) {
		const d = Object.getOwnPropertyDescriptor(proto, name);
		if (!d || !d.set) continue;
		Object.defineProperty(proto, name, {
			...d,
			set(v) {
				d.set.call(this, v);
				if (isRange(this)) fillRange(this);
			},
		});
	}
	for (const name of ['stepUp', 'stepDown']) {
		const f = proto[name];
		if (typeof f !== 'function') continue;
		proto[name] = function (...args) {
			const r = f.apply(this, args);
			if (isRange(this)) fillRange(this);
			return r;
		};
	}
	const ATTRS = new Set(['value', 'min', 'max', 'step', 'type']);
	const setAttribute = Element.prototype.setAttribute;
	Element.prototype.setAttribute = function (name, value) {
		const r = setAttribute.call(this, name, value);
		if (this instanceof HTMLInputElement && isRange(this) && ATTRS.has(String(name).toLowerCase())) fillRange(this);
		return r;
	};
	document.addEventListener('input', e => e.target instanceof HTMLInputElement && isRange(e.target) && fillRange(e.target), true);
}
followRangeFills();

const SPEED_PRESETS = [0.5, 0.75, 1, 1.25, 1.5, 2];
const MODIFIER_SPEEDS = {SS: 0.85, FS: 1.2, SF: 1.5};
const MODIFIER_NAMES = {SS: 'Slower Song', FS: 'Faster Song', SF: 'Super Fast Song'};

// 'SS' / 'FS' / 'SF' at that modifier's speed, else null.
function speedModifier(speed) {
	for (const [m, v] of Object.entries(MODIFIER_SPEEDS)) if (Math.abs(speed - v) < 1e-4) return m;
	return null;
}

export class Ui {
	// actions: {loaded(), playing(), finished(), togglePlay(), restart(), seek(t), currentTime(), duration(),
	// setSpeed(rate), setVolume(v), openFiles(files), copyUrl(withTime, withCamera), openInApp(), previous(), next()}
	constructor(player, settings, actions) {
		this.player = player;
		this.settings = settings;
		this.actions = actions;
		this.duration = 0;
		this.lastWrite = 0;
		this.text = {};
		this.timelineData = null;
		this.missWindows = [];
		this.baseSpeed = 1;
		this.modifierSpeed = null;
		this.userActive = true;
		this.manualHidden = false;
		// the overlay's collapsed mode keeps the bar shown
		this.keepShown = false;
		this.notification = new HotkeyNotification();
		this.notification.onChange = () => this.emitPanels();
		// a note goes at the first tap or click anywhere
		document.addEventListener('pointerdown', () => this.notification.noted && this.notification.hide(), true);
		this.notify = (text, name, link, note) => this.notification.show(text, name, link, note);
		this.help = new HotkeyHelp(this.notify);
		this.help.onChange = () => this.emitPanels();
		// listeners of the panels' open state (the overlay reports the open ones as regions)
		this.panelListeners = [];

		this.controls = $('controls');
		this.pauseButton = $('controlsPause');
		this.songProgress = $('songProgress');
		this.songDuration = $('songDuration');
		this.songBeat = $('songBeat');
		this.mapView = false;
		this.speedSliders = [...document.querySelectorAll('.speedSlider')];
		this.speedLabels = [...document.querySelectorAll('.songSpeedPercent')];
		this.effectiveSpeedLabels = [...document.querySelectorAll('.songEffectiveSpeed')];
		this.timeline = new Timeline(player, settings, {
			loaded: () => actions.loaded(),
			duration: () => actions.duration(),
			currentTime: () => actions.currentTime(),
			seek: t => this.seek(t),
			speed: () => this.baseSpeed,
			beats: () => this.showsBeats(),
		});

		this.setupPause();
		this.setupSpeed();
		this.setupVolume();
		this.setupPanels();
		this.setupDetails();
		this.setupTimePlace();
		this.setupFullscreen();
		this.setupContextMenu();
		this.setupHotkeys();
		this.setupWheelSeek();
		this.setupActivity();
		// the markup's ranges; later changes fill themselves
		fillRanges();
		applyMotion(settings.get('uiAnimations'));
		if (REDUCE) REDUCE.addEventListener('change', () => applyMotion(settings.get('uiAnimations')));
		settings.onChange((s, key) => (key === null || key === 'uiAnimations') && applyMotion(settings.get('uiAnimations')));
		settings.onChange((s, key) => {
			if (key === null || /^(autoSpeedControls|speedSlow|offsetSlow|slowOn)/.test(key)) this.computeMissWindows();
			if (key === null || /Markers$/.test(key)) this.timeline.drawMarkers();
		});
		// the bar's hidden objects / Zen Mode pill: a click opens their settings
		this.hiddenState = {names: [], zen: false};
		$('hiddenObjects').addEventListener('click', e => {
			e.stopPropagation();
			const {names, zen} = this.hiddenState;
			this.toggleSettings(true);
			this.showTab(zen && !names.length ? 'mapview' : 'player');
			if (names.length) $('objectsSection').scrollIntoView({block: 'start'});
		});
	}

	// The bar's pill, so a forgotten object switch is seen whenever the bar shows. `all`: every kind is hidden.
	setHiddenObjects(names, zen, all = false) {
		this.hiddenState = {names: [...names], zen: !!zen};
		const pill = $('hiddenObjects');
		const label = n => (n === 'decor' ? 'decorative walls' : n);
		const list = all ? 'All objects' : names.map((n, i) => (i ? label(n) : label(n)[0].toUpperCase() + label(n).slice(1))).join(', ');
		const parts = [];
		if (zen) parts.push('Zen Mode');
		if (names.length) parts.push(`${list} hidden`);
		pill.hidden = !parts.length;
		$('hiddenObjectsText').textContent = parts.join(' · ');
		pill.title = (zen ? "The map preview plays in Zen Mode (Map view tab). " : '') + (names.length ? `Not drawn: ${names.map(label).join(', ')} (Player tab, Objects; for this page only).` : '') + ' Click to change.';
	}

	loaded() {
		this.controls.classList.add('challengeLoaded');
		this.emitPanels();
	}

	reset() {
		this.timeline.reset();
		this.timelineData = null;
		this.timelineKey = null;
		this.timelineCheckedAt = 0;
		this.missWindows = [];
		this.songProgress.textContent = formatSeconds(0);
		this.songDuration.textContent = '-:--';
		this.songBeat.textContent = '';
		this.modifierSpeed = null;
		this.renderSpeedPresets();
		this.text = {};
	}

	// Without ?speed: the replay's own speed (info.speed, else its SS / FS / SF modifier's, marked among the presets).
	setReplaySpeed(info, fromUrl) {
		if (fromUrl) return;
		let speed = 1;
		if (info.speed > 0.0001) {
			speed = info.speed;
		} else {
			const mods = (info.modifiers || '').split(',');
			for (const [m, v] of Object.entries(MODIFIER_SPEEDS)) {
				if (!mods.includes(m)) continue;
				speed = v;
				this.modifierSpeed = [m, v];
			}
		}
		this.renderSpeedPresets();
		this.speedHandler(speed);
	}

	setupPause() {
		this.pauseButton.addEventListener('click', e => {
			e.preventDefault();
			this.togglePlayback();
		});
		$('barPrevious').addEventListener('click', () => this.actions.previous());
		$('barNext').addEventListener('click', () => this.actions.next());
	}

	togglePlayback() {
		if (this.actions.finished()) this.actions.restart();
		else this.actions.togglePlay();
	}

	seek(time) {
		this.actions.seek(time);
		this.timeline.setProgress(time, this.actions.duration());
	}

	// While frames stream the timeline is rebuilt as they arrive, every 2 s at most.
	refreshTimeline(now, force) {
		if (!this.actions.loaded() || !(this.duration > 0)) return;
		if (!force && this.timelineCheckedAt && now - this.timelineCheckedAt < 2000) return;
		this.timelineCheckedAt = now;
		const status = JSON.parse(this.player.replay_status());
		const key = `${status.framesReceived}|${this.duration}`;
		if (key === this.timelineKey && !force) return;
		this.timelineKey = key;
		const data = JSON.parse(this.player.timeline());
		if (!data.accuracy) return;
		this.timelineData = data;
		this.timeline.setData(data);
		this.computeMissWindows();
	}

	setupSpeed() {
		this.speedSliders.forEach(el => {
			el.addEventListener('input', () => this.speedHandler(el.value));
			el.addEventListener(
				'wheel',
				e => {
					e.preventDefault();
					e.stopPropagation();
					this.speedHandler(Math.max(0, Math.min(2, parseFloat(el.value) + (e.deltaY < 0 ? 0.01 : -0.01))));
				},
				{passive: false}
			);
		});
		$('speedButton').addEventListener('wheel', e => {
			e.preventDefault();
			this.speedHandler(Math.max(0, Math.min(2, this.baseSpeed + (e.deltaY < 0 ? 0.05 : -0.05))));
		}, {passive: false});
		this.renderSpeedPresets();
		this.speedHandler(this.baseSpeed);
	}

	renderSpeedPresets() {
		const box = $('speedPresets');
		box.textContent = '';
		const presets = SPEED_PRESETS.map(v => [v + 'x', v, false]);
		if (this.modifierSpeed) presets.push([this.modifierSpeed[0], this.modifierSpeed[1], true]);
		presets.sort((a, b) => a[1] - b[1]);
		for (const [label, v, modifier] of presets) {
			const b = document.createElement('button');
			b.textContent = label;
			b.dataset.speed = v;
			b.className = modifier ? 'modifier' : '';
			b.title = modifier ? `The replay's ${label} modifier (${v}x)` : `${v}x`;
			b.addEventListener('click', () => this.speedHandler(v));
			box.appendChild(b);
		}
		this.markSpeedPreset();
	}

	markSpeedPreset() {
		$('speedPresets').querySelectorAll('button').forEach(b => b.classList.toggle('active', Math.abs(parseFloat(b.dataset.speed) - this.baseSpeed) < 1e-4));
	}

	// The user's base speed; the song runs at the effective one (the mistakes slow-mo). At a modifier's speed the bar's
	// button shows its name.
	speedHandler(value) {
		this.baseSpeed = Math.round(parseFloat(value) * 10000) / 10000;
		this.speedSliders.forEach(el => (el.value = this.baseSpeed));
		const modifier = speedModifier(this.baseSpeed);
		this.speedLabels.forEach(el => (el.textContent = el.closest('#speedButton') ? modifier || this.baseSpeed + 'x' : this.baseSpeed + 'x' + (modifier ? ` (${modifier})` : '')));
		$('speedButton').title = `Replay speed: ${modifier ? `${MODIFIER_NAMES[modifier]}, ` : ''}${this.baseSpeed}x (- / +)`;
		this.markSpeedPreset();
		this.actions.setSpeed(this.effectiveSpeed());
	}

	// [time + offsetSlowBeginning, time + offsetSlowEnding] around the chosen mistakes, merged.
	computeMissWindows() {
		this.missWindows = [];
		const s = this.settings.settings;
		if (!s.autoSpeedControls || !this.timelineData) return;
		const start = parseFloat(s.offsetSlowBeginning || 0);
		const end = parseFloat(s.offsetSlowEnding || 0);
		const windows = this.timelineData.markers
			.filter(m => (m.type === 'miss' && s.slowOnMiss) || (m.type === 'badCut' && s.slowOnBadCut) || (m.type === 'bomb' && s.slowOnBomb))
			.map(m => {
				const a = Math.max(0, m.time + start);
				return [a, Math.max(a, m.time + end)];
			})
			.sort((a, b) => a[0] - b[0]);
		const merged = [];
		for (const w of windows) {
			const cur = merged[merged.length - 1];
			if (cur && w[0] <= cur[1]) cur[1] = Math.max(cur[1], w[1]);
			else merged.push(w.slice());
		}
		this.missWindows = merged;
	}

	inMissWindow(t) {
		for (const w of this.missWindows) if (t >= w[0] && t <= w[1]) return [true, t - w[0]];
		return [false, 0];
	}

	// base · the slow multiplier, ramped in over |offsetSlowBeginning| / 3
	effectiveSpeed() {
		const s = this.settings.settings;
		if (!s.autoSpeedControls) return this.baseSpeed;
		const slow = Math.max(0.01, parseFloat(s.speedSlow || 0.2));
		const [inZone, into] = this.inMissWindow(this.actions.currentTime());
		if (!inZone) return this.baseSpeed;
		const ramp = Math.abs(parseFloat(s.offsetSlowBeginning || 0)) / 3;
		const mult = into < ramp ? (into / ramp) * slow + (1 - into / ramp) : slow;
		return this.baseSpeed * mult;
	}

	updateAutoSpeed(t) {
		const effective = this.effectiveSpeed();
		if (effective !== this.lastEffective) {
			this.lastEffective = effective;
			this.actions.setSpeed(effective);
		}
		const [inZone] = this.inMissWindow(t);
		const label = inZone ? `${Math.round(effective * 100) / 100}x` : '';
		if (label !== this.text.effective) {
			this.text.effective = label;
			this.effectiveSpeedLabels.forEach(el => {
				el.classList.toggle('on', inZone);
				el.textContent = label ? '→ ' + label : '';
			});
		}
	}

	// The bar's popover and the Audio tab show the same volume settings: every control names its key in data-key. The
	// controls, labels, the bar's icon and the song follow the effective values on every change.
	setupVolume() {
		const s = this.settings;
		const controls = key => [...document.querySelectorAll(`input[data-key="${key}"]`)];
		const delay = controls('soundDelay');
		const levels = () => volumeLevels(key => s.get(key));
		const put = (inputs, v) => inputs.forEach(el => (el.value = v));
		const label = (cls, text) => document.querySelectorAll(cls).forEach(el => (el.textContent = text));
		const LABELS = {volume: '.volumeMasterLabel', musicMix: '.volumeMusicLabel', hitSoundMix: '.volumeHitsLabel'};
		const show = () => {
			const v = levels();
			const values = {volume: v.master, musicMix: v.music, hitSoundMix: v.hits};
			VOLUME_KEYS.forEach(key => {
				put(controls(key), values[key]);
				label(LABELS[key], pct(values[key]));
			});
			const name = volumeIcon(v.master);
			if (name !== this.text.volumeIcon) {
				this.text.volumeIcon = name;
				$('controlsVolume').innerHTML = icon(name);
			}
			this.actions.setVolume(v.song);
		};
		// stored as a range stores it: a string
		const set = (key, v) => {
			s.settings[key] = String(clamp01(v));
			s.sync(key);
		};
		this.masterVolume = () => levels().master;
		this.setMasterVolume = v => set('volume', v);
		VOLUME_KEYS.forEach(key => controls(key).forEach(el => el.addEventListener('input', () => set(key, parseFloat(el.value)))));
		s.onChange((x, key) => {
			if (key === null || VOLUME_KEYS.includes(key)) show();
		});
		const setDelay = v => {
			v = parseFloat(v) || 0;
			s.set('soundDelay', v);
			put(delay, v);
			label('.songDelayPercent', v.toFixed(2) + 's');
		};
		delay.forEach(el => {
			el.addEventListener('input', () => setDelay(el.value));
			el.addEventListener('dblclick', () => setDelay(0));
		});
		setDelay(s.get('soundDelay'));
		// the popover's Simple | Mixer switch (volumeMixed), also in the Audio tab
		const modes = [...document.querySelectorAll('.volumeMode')];
		const showMode = () => {
			const mixed = !!s.get('volumeMixed');
			$('volumeSliderContainer').classList.toggle('mixed', mixed);
			modes.forEach(m =>
				m.querySelectorAll('button').forEach(b => {
					const on = (b.dataset.mixed === 'true') === mixed;
					b.classList.toggle('active', on);
					b.setAttribute('aria-pressed', String(on));
				})
			);
		};
		modes.forEach(m =>
			m.querySelectorAll('button').forEach(b =>
				b.addEventListener('click', () => {
					s.set('volumeMixed', b.dataset.mixed === 'true');
					showMode();
					this.emitPanels();
				})
			)
		);
		showMode();
		// an imported settings file
		s.onChange((x, key) => {
			if (key !== null) return;
			showMode();
			put(delay, parseFloat(s.get('soundDelay')) || 0);
			label('.songDelayPercent', (parseFloat(s.get('soundDelay')) || 0).toFixed(2) + 's');
		});
		// the wheel moves a popover slider (unless a map's request holds it); on the volume button, the master
		const popover = $('volumeSliderContainer');
		const wheel = (el, key) =>
			el.addEventListener(
				'wheel',
				e => {
					e.preventDefault();
					e.stopPropagation();
					if (!el.disabled) set(key, stepVolume(parseFloat(s.get(key)), e.deltaY < 0, false));
				},
				{passive: false}
			);
		VOLUME_KEYS.forEach(key => controls(key).forEach(el => popover.contains(el) && wheel(el, key)));
		wheel($('controlsVolume'), 'volume');
		show();
	}

	// The bar stays shown while one is open.
	openPanels() {
		const open = [];
		if ($('settingsContainer').classList.contains('settingsActive')) open.push($('settingsContainer'));
		document.querySelectorAll('.popoverHost.open > .popover').forEach(p => open.push(p));
		document.querySelectorAll('.chip.open > .card, .chip:hover > .card, .chip:focus-within > .card').forEach(c => !open.includes(c) && open.push(c));
		if ($('ctxMenu').classList.contains('open')) open.push($('ctxMenu'));
		// the "Add to playlist" dialog; its backdrop is no region: the page under it stays the host's
		if ($('playlistPicker').classList.contains('open')) open.push($('playlistPickerDialog'));
		const picker = document.getElementById('previewPicker');
		if (picker && !picker.hidden) open.push(picker);
		return open;
	}

	// The open panels and those still playing their exit transition, so a closing panel keeps its overlay region until
	// it is gone.
	shownPanels() {
		const all = [$('settingsContainer'), ...document.querySelectorAll('.popover'), ...document.querySelectorAll('.card'), $('ctxMenu'), ...document.querySelectorAll('.previewPicker, .liveCard')];
		const shown = all.filter(el => el.getClientRects().length > 0);
		if ($('playlistPicker').classList.contains('open')) shown.push($('playlistPickerDialog'));
		return shown;
	}

	onPanels(fn) {
		this.panelListeners.push(fn);
	}

	emitPanels() {
		this.panelListeners.forEach(fn => fn());
	}

	closePanels(except) {
		if (except !== 'settings') $('settingsContainer').classList.remove('settingsActive');
		document.querySelectorAll('.popoverHost.open').forEach(p => p.id !== except && p.classList.remove('open'));
		document.querySelectorAll('.chip.open').forEach(c => c.id !== except && c.classList.remove('open'));
		$('settingsButton').classList.toggle('active', $('settingsContainer').classList.contains('settingsActive'));
		this.emitPanels();
	}

	toggleSettings(open) {
		const panel = $('settingsContainer');
		const on = open === undefined ? !panel.classList.contains('settingsActive') : open;
		this.closePanels('settings');
		panel.classList.toggle('settingsActive', on);
		$('settingsButton').classList.toggle('active', on);
		if (on) {
			this.revealTab();
			this.restoreTabScroll();
		}
		this.emitPanels();
	}

	showTab(name) {
		const open = $('settingsContainer').classList.contains('settingsActive');
		const active = document.querySelector('.settings-tab-pane.active');
		if (open && active) this.tabScroll[active.dataset.tab] = this.tabContent.scrollTop;
		document.querySelectorAll('.settings-tab-button').forEach(b => b.classList.toggle('active', b.dataset.tab === name));
		document.querySelectorAll('.settings-tab-pane').forEach(p => p.classList.toggle('active', p.dataset.tab === name));
		if (open) {
			this.revealTab();
			this.restoreTabScroll();
		}
	}

	setCinemaMap(on) {
		this.showLoadTab('cinema', on);
	}

	// the played difficulty requires or suggests Chroma
	setChromaMap(on) {
		this.showLoadTab('chroma', on);
	}

	setMapViewTab(on) {
		this.showLoadTab('mapview', on);
	}

	// A tab shown only for some loads: while it is hidden the panel shows Graphics, and the tab opens again when it
	// comes back.
	showLoadTab(tab, on) {
		const button = document.querySelector(`.settings-tab-button[data-tab="${tab}"]`);
		if (!button) return;
		button.hidden = !on;
		const active = document.querySelector('.settings-tab-button.active');
		if (on && this.tabPending[tab]) {
			this.tabPending[tab] = false;
			this.showTab(tab);
		} else if (!on && active === button) {
			this.tabPending[tab] = true;
			this.showTab('graphics');
		}
	}

	// The tabs share one scroll box; each keeps its own position.
	restoreTabScroll() {
		const active = document.querySelector('.settings-tab-pane.active');
		this.tabContent.scrollTop = (active && this.tabScroll[active.dataset.tab]) || 0;
	}

	// Scrolls the active tab into the (phone width) tab strip; only while the panel shows: a closed one has no layout.
	revealTab() {
		const active = document.querySelector('.settings-tab-button.active');
		if (active) active.scrollIntoView({block: 'nearest', inline: 'nearest'});
	}

	setupPanels() {
		this.tabScroll = {};
		this.tabPending = {};
		this.tabContent = document.querySelector('#settingsContainer .tab-content');
		this.tabContent.addEventListener(
			'scroll',
			() => {
				const active = document.querySelector('.settings-tab-pane.active');
				if (active && $('settingsContainer').classList.contains('settingsActive')) this.tabScroll[active.dataset.tab] = this.tabContent.scrollTop;
			},
			{passive: true}
		);
		$('settingsButton').addEventListener('click', e => {
			e.stopPropagation();
			this.toggleSettings();
		});
		$('settingsClose').addEventListener('click', () => this.toggleSettings(false));
		document.querySelectorAll('.settings-tab-button').forEach(b =>
			b.addEventListener('click', () => {
				this.showTab(b.dataset.tab);
				this.settings.set('settingsTab', b.dataset.tab);
				// another tab chosen: the next Cinema or Chroma map or map view does not take it over
				this.tabPending = {};
			})
		);
		const tab = this.settings.get('settingsTab');
		// a saved load-only tab opens once a load shows it
		if (tab === 'cinema' || tab === 'chroma' || tab === 'mapview') this.tabPending[tab] = true;
		else if (tab && document.querySelector(`.settings-tab-button[data-tab="${tab}"]`)) this.showTab(tab);
		[['speedButton', 'speedControl'], ['controlsVolume', 'volumeControl']].forEach(([button, host]) =>
			$(button).addEventListener('click', e => {
				e.stopPropagation();
				const on = !$(host).classList.contains('open');
				this.closePanels(host);
				$(host).classList.toggle('open', on);
				this.emitPanels();
			})
		);
		// the chips' cards: hover / focus on a mouse; on touch a tap on the chip toggles, but not one inside the open card
		// (a press to select its text must not close it)
		document.querySelectorAll('.chip').forEach(chip => {
			chip.addEventListener('pointerup', e => {
				if (e.pointerType === 'mouse' || e.target.closest('a, button, .card')) return;
				const on = !chip.classList.contains('open');
				this.closePanels(chip.id);
				chip.classList.toggle('open', on);
				this.emitPanels();
			});
			['mouseenter', 'mouseleave', 'focusin', 'focusout'].forEach(ev => chip.addEventListener(ev, () => requestAnimationFrame(() => this.emitPanels())));
		});
		// a click elsewhere closes the open panels
		document.addEventListener('click', e => {
			if ($('ctxMenu').classList.contains('open') && !e.target.closest('#ctxMenu')) {
				$('ctxMenu').classList.remove('open');
				this.emitPanels();
			}
			// the path at dispatch: a click whose target its own handler re-rendered away is still inside its panel
			if (e.composedPath().some(n => n.nodeType === 1 && n.matches('#settingsContainer, #settingsButton, .popoverHost, .chip'))) return;
			if (document.querySelector('#settingsContainer.settingsActive, .popoverHost.open, .chip.open')) this.closePanels();
		});
		document.addEventListener('keydown', e => {
			if (e.keyCode === 27 && document.querySelector('#settingsContainer.settingsActive, .popoverHost.open, .chip.open')) this.closePanels();
		});
		$('exportSettings').addEventListener('click', () => this.settings.exportFile());
		const picker = $('importSettingsPicker');
		$('importSettings').addEventListener('click', () => picker.click());
		picker.addEventListener('input', () => {
			const file = picker.files[0];
			if (file) file.text().then(text => this.settings.importText(text));
			picker.value = '';
		});
		const file = $('file');
		$('openFiles').addEventListener('click', () => file.click());
		file.addEventListener('change', () => file.files.length && this.actions.openFiles([...file.files]));
		$('openInAppButton').addEventListener('click', () => this.actions.openInApp());
		setupPanel(this.settings);
	}

	// On a narrow screen the song and player chips sit in the top left corner beside Home and free the bar; their cards
	// read the corner's bottom edge from --corner-bottom (kept by a ResizeObserver: no layout read per frame).
	setupDetails() {
		const corner = $('corner');
		const root = document.documentElement;
		// the layout box: the hidden corner's 6 px lift is a transform
		const keep = () => root.style.setProperty('--corner-bottom', corner.offsetTop + corner.offsetHeight + 'px');
		if (typeof ResizeObserver === 'function') new ResizeObserver(keep).observe(corner);
		window.addEventListener('resize', keep);
		this.detailsMini = false;
		this.detailsNarrow = typeof window.matchMedia === 'function' ? window.matchMedia('(max-width: 520px)') : null;
		if (this.detailsNarrow) this.detailsNarrow.addEventListener('change', () => this.placeDetails());
		this.placeDetails();
		keep();
	}

	// `mini`: whether the overlay's mini view shows; its chips are always in the bar (the corner would sit over the host's
	// page, outside the player's regions). Without it the last state stays.
	placeDetails(mini) {
		if (typeof mini === 'boolean') this.detailsMini = mini;
		const inBar = this.detailsMini || !(this.detailsNarrow && this.detailsNarrow.matches);
		const chips = [$('songChip'), $('playerChip')];
		if (inBar) {
			const bar = $('infoChips');
			if (chips[0].parentNode === bar) return;
			const anchor = [...bar.children].find(c => c.id !== 'backToPreview') || null;
			chips.forEach(c => bar.insertBefore(c, anchor));
		} else {
			const details = $('details');
			if (chips[0].parentNode === details) return;
			details.append(...chips);
		}
		this.emitPanels();
	}

	// barCenterTime: #barMid moves out of #barLeft into the row's centre while the sides fit beside it. Widths are read
	// when something resizes, never per frame.
	setupTimePlace() {
		this.barRow = $('barRow');
		this.barMid = $('barMid');
		this.timeCentered = false;
		const place = () => this.placeTime();
		if (typeof ResizeObserver === 'function') {
			const ro = new ResizeObserver(place);
			[this.barRow, this.barMid, $('barRight')].forEach(el => ro.observe(el));
		}
		window.addEventListener('resize', place);
		this.settings.onChange((s, key) => (key === null || key === 'barCenterTime') && place());
		place();
	}

	placeTime() {
		// the left group's least width: a chip that shrinks keeps an icon's 48 px
		const shown = el => el.getClientRects().length > 0;
		const buttons = [...$('barLeft').children].filter(el => el.classList.contains('barButton') && shown(el));
		const chips = [...$('infoChips').children].filter(shown);
		const left = buttons.reduce((w, el) => w + el.offsetWidth + 4, 0) + chips.reduce((w, el) => w + (getComputedStyle(el).flexShrink === '0' ? el.offsetWidth : Math.min(el.offsetWidth, 48)) + 6, 0);
		const on = centerLayout(!!this.settings.get('barCenterTime'), {row: this.barRow.clientWidth, mid: this.barMid.offsetWidth, right: $('barRight').offsetWidth, left});
		if (on === this.timeCentered) return;
		this.timeCentered = on;
		this.barRow.classList.toggle('centered', on);
		if (on) this.barRow.insertBefore(this.barMid, $('barRight'));
		else $('barLeft').insertBefore(this.barMid, $('infoChips'));
		this.emitPanels();
	}

	// A map preview, or a replay opened in the map view.
	setMapView(on) {
		this.mapView = !!on;
		// the map view's chips and tools come and go: place the time once they are laid out
		requestAnimationFrame(() => this.placeTime());
	}

	showsBeats() {
		return beatsShown(this.settings.get('beatTime'), this.mapView);
	}

	// The browser's fullscreen where it has one, else the page's own: its controls hide while idle, paused or not, and a
	// tap brings them back.
	setupFullscreen() {
		const buttons = [...document.querySelectorAll('.controlsFullscreen')];
		const way = fullscreenWay(document, document.body);
		this.fullscreenKind = way.kind;
		this.pageFullscreen = false;
		this.fullscreenListeners = [];
		this.fullscreenElement = () => way.element();
		this.inFullscreen = () => !!way.element() || this.pageFullscreen;
		const mark = () => {
			const on = this.inFullscreen();
			buttons.forEach(el => {
				el.classList.toggle('inFullscreen', on);
				el.title = on ? 'Exit fullscreen (f)' : 'Enter fullscreen (f)';
			});
			document.documentElement.classList.toggle('pageFullscreen', this.pageFullscreen);
			this.fullscreenListeners.forEach(fn => fn(on));
		};
		const hint = homeScreenHint(navigator, typeof matchMedia === 'function' ? q => matchMedia(q) : null);
		let hinted = false;
		this.setPageFullscreen = on => {
			if (this.pageFullscreen === !!on) return;
			this.pageFullscreen = !!on;
			mark();
			this.updateShowControls();
			if (on && hint && !hinted) {
				hinted = true;
				this.notify('Controls hide until you tap', 'expand', null, 'Safari on iPhone can’t go fullscreen: for the whole screen, Share → Add to Home Screen.');
			}
		};
		this.exitFullscreen = () => {
			if (way.element()) way.exit().catch(() => {});
			else this.setPageFullscreen(false);
		};
		// called right before entering (the overlay expands its mini view first); the function it returns undoes that when
		// the browser refuses
		this.beforeFullscreen = null;
		this.toggleFullscreen = () => {
			if (this.inFullscreen()) return this.exitFullscreen();
			const undo = this.beforeFullscreen ? this.beforeFullscreen() : null;
			if (way.kind === 'page') this.setPageFullscreen(true);
			else way.request().catch(() => undo && undo());
		};
		buttons.forEach(el => el.addEventListener('click', () => this.toggleFullscreen()));
		if (way.events) document.addEventListener(way.events.change, mark);
		// Esc ends the page's own fullscreen as the browser's ends its own
		document.addEventListener('keydown', e => e.key === 'Escape' && this.pageFullscreen && this.setPageFullscreen(false));
	}

	onFullscreenChange(fn) {
		this.fullscreenListeners.push(fn);
	}

	setupContextMenu() {
		const menu = $('ctxMenu');
		$('view').addEventListener('contextmenu', e => {
			e.preventDefault();
			menu.classList.add('open');
			const w = menu.offsetWidth;
			const h = menu.offsetHeight;
			menu.style.left = Math.max(4, Math.min(window.innerWidth - w - 4, e.clientX - 10)) + 'px';
			menu.style.top = Math.max(4, Math.min(window.innerHeight - h - 4, e.clientY - 10)) + 'px';
			this.emitPanels();
		});
		const copy = text => {
			if (navigator.clipboard) navigator.clipboard.writeText(text).catch(() => {});
			this.notify('Link copied', 'link');
		};
		$('copyURL').addEventListener('click', () => copy(this.actions.copyUrl(false, false)));
		$('copyURLtime').addEventListener('click', () => copy(this.actions.copyUrl(true, false)));
		$('copyURLcamera').addEventListener('click', () => copy(this.actions.copyUrl(true, true)));
		$('openInApp').addEventListener('click', () => {
			menu.classList.remove('open');
			this.emitPanels();
			this.actions.openInApp();
		});
		// "Add to playlist" swaps the menu for its dialog: the overlay's regions follow both
		$('addToPlaylist').addEventListener('click', () => this.emitPanels());
		new MutationObserver(() => this.emitPanels()).observe($('playlistPicker'), {attributes: true, attributeFilter: ['class']});
	}

	// The arrow keys' step (seconds at 1x) times the speed.
	skipStep(shift) {
		const v = this.settings.num(shift ? 'skipSecondsShift' : 'skipSeconds');
		return Math.max(0.01, this.baseSpeed * (v > 0 ? v : 0));
	}

	// The wheel over the scene seeks as over the timeline; Ctrl / Cmd + wheel stays the browser's zoom, and the overlay's
	// collapsed mini view leaves the wheel to the host page. `sceneWheel` (the map view's steps) takes it first.
	setupWheelSeek() {
		this.sceneWheel = null;
		$('view').addEventListener(
			'wheel',
			e => {
				if (this.sceneWheel && this.sceneWheel(e)) return;
				if (!this.settings.get('wheelSeek') || e.ctrlKey || e.metaKey || !this.actions.loaded()) return;
				if (document.documentElement.classList.contains('collapsed')) return;
				if (!e.deltaY && !(e.shiftKey && e.deltaX)) return;
				e.preventDefault();
				const d = this.actions.duration();
				this.seek(Math.max(0, Math.min(d > 0 ? d : Infinity, wheelSeekTime(this.actions.currentTime(), e, this.baseSpeed))));
			},
			{passive: false}
		);
	}

	setupHotkeys() {
		document.addEventListener('keydown', e => {
			if (e.target && e.target.tagName === 'INPUT' && e.target.type === 'text') return;
			const a = this.actions;
			const k = e.keyCode;
			if (e.key === ' ' || k == 75) {
				// space / k
				if (e.key === ' ') e.preventDefault();
				this.togglePlayback();
			}
			if (k === 70 && !e.shiftKey) {
				// f
				this.notify(this.inFullscreen() ? 'Exit Fullscreen' : 'Fullscreen', 'expand');
				this.toggleFullscreen();
			}
			if (!a.loaded()) return;
			if (k === 39 || k == 76) this.seek(a.currentTime() + this.skipStep(e.shiftKey));
			if (k === 37 || k == 74) this.seek(Math.max(0, a.currentTime() - this.skipStep(e.shiftKey)));
			if (k === 190 || k === 188) {
				// . / , : a beat (shift: 0.1 beat) through the map's BPM changes
				const step = (e.shiftKey ? 0.1 : 1) * (k === 190 ? 1 : -1);
				this.seek(Math.max(0, this.player.beat_to_time(this.player.time_to_beat(a.currentTime()) + step)));
				this.notify(`${step > 0 ? '+' : '-'}${e.shiftKey ? '0.1 Beat' : '1 Beat'}`, step > 0 ? 'step-forward' : 'step-backward');
			}
			if (!e.ctrlKey && (k === 189 || k === 173 || k === 187 || k === 61)) {
				// - / +
				const up = k === 187 || k === 61;
				const change = e.shiftKey ? 0.01 : 0.1;
				const speed = up ? Math.min(this.baseSpeed + change, 2) : Math.max(this.baseSpeed - change, 0);
				this.speedHandler(speed);
				this.notify(`Speed: ${(speed * 100).toFixed(0)}%`, 'gauge-simple');
			}
			if (k === 85) {
				// u
				this.settings.set('autoSpeedControls', !this.settings.get('autoSpeedControls'));
				this.settings.refreshInputs();
				this.notify(`Slow-mo on mistakes: ${this.settings.get('autoSpeedControls') ? 'On' : 'Off'}`, 'robot');
			}
			if (k === 79) {
				// o
				this.settings.set('loopReplays', !this.settings.get('loopReplays'));
				this.settings.refreshInputs();
				this.notify(`Loop Replays: ${this.settings.get('loopReplays') ? 'On' : 'Off'}`, 'repeat');
			}
		});
		document.addEventListener('keydown', e => {
			if (e.target && e.target.tagName === 'INPUT' && e.target.type === 'text') return;
			const k = e.keyCode;
			if (k === 38 || k === 40) {
				// up / down: the master
				e.preventDefault();
				const v = stepVolume(this.masterVolume(), k === 38, e.shiftKey);
				this.setMasterVolume(v);
				this.notify(`Volume: ${Math.round(v * 100)}%`, k === 38 ? 'volume-up' : 'volume-down');
			}
			if (k === 77 && !e.ctrlKey) {
				// m
				const m = toggleMute(this.masterVolume(), this.lastVolume);
				this.lastVolume = m.saved;
				this.setMasterVolume(m.master);
				this.notify(m.saved != null ? 'Muted' : 'Unmuted', m.saved != null ? 'volume-mute' : 'volume-up');
			}
			if (k === 72) {
				// h
				this.manualHidden = !this.manualHidden;
				this.notify(this.manualHidden ? 'Controls: Hidden' : 'Controls: Visible', this.manualHidden ? 'eye-slash' : 'eye');
				this.updateShowControls();
			}
		});
	}

	// The user is active while the pointer moved in the last 3 s, is over the bar or a panel, or a panel is open.
	setupActivity() {
		let activity = true;
		let over = false;
		let timeout = null;
		['mousemove', 'touchstart', 'touchmove', 'pointerdown'].forEach(e => document.addEventListener(e, () => (activity = true), {passive: true}));
		// a mouse only: a tap's compatibility mouseenter on a touch screen has no mouseleave until the next tap elsewhere
		['controls', 'playlistPanel', 'settingsContainer', 'details'].forEach(id => {
			$(id).addEventListener('pointerenter', e => e.pointerType === 'mouse' && (over = true));
			$(id).addEventListener('pointerleave', e => e.pointerType === 'mouse' && (over = false));
		});
		// the controls stay while a note shows (it never sits over the bare scene); its end counts as activity
		const noteUp = () => this.notification.showing && this.notification.noted;
		setInterval(() => {
			if (over || this.openPanels().length || noteUp()) {
				if (noteUp()) activity = true;
				this.setActive(true);
				return;
			}
			if (!activity) return;
			activity = false;
			this.setActive(true);
			clearTimeout(timeout);
			timeout = setTimeout(() => !activity && !over && !noteUp() && this.setActive(false), 3000);
		}, 250);
	}

	setActive(active) {
		if (active === this.userActive) return;
		this.userActive = active;
		this.updateShowControls();
	}

	// The page's own fullscreen hides the controls while idle, paused too.
	updateShowControls() {
		const show = this.keepShown || (this.manualHidden ? false : this.userActive || (!this.actions.playing() && !this.pageFullscreen));
		// a note never stays over the scene without the controls
		if (!show && this.notification.noted) this.notification.hide();
		if (show !== this.text.show) {
			this.text.show = show;
			document.body.classList.toggle('showControls', show);
			this.emitPanels();
		}
	}

	// Per frame. `buffered`: the playable prefix while files stream, {fraction, title}, or null.
	update(t, {duration, playing, buffered}) {
		const now = performance.now();
		this.duration = duration || 0;
		const state = playing ? 'pause' : 'play';
		if (state !== this.text.button) {
			this.text.button = state;
			this.pauseButton.classList.remove('play', 'pause');
			this.pauseButton.classList.add(state);
			this.updateShowControls();
		}
		if (now - this.lastWrite < 100) return;
		this.lastWrite = now;
		const progress = formatSeconds(t);
		if (progress !== this.text.progress) this.songProgress.textContent = this.text.progress = progress;
		const total = this.duration > 0 ? formatSeconds(this.duration) : '-:--';
		if (total !== this.text.total) this.songDuration.textContent = this.text.total = total;
		let beat = '';
		if (this.actions.loaded() && this.showsBeats()) {
			const text = formatBeat(this.player.time_to_beat(t));
			if (text) beat = ` · <b>${text}</b>`;
		}
		if (beat !== this.text.beat) this.songBeat.innerHTML = this.text.beat = beat;
		this.timeline.setProgress(t, this.duration);
		this.timeline.setBuffered(buffered ? buffered.fraction : null, buffered ? buffered.title : '');
		this.refreshTimeline(now);
		if (this.actions.loaded()) this.updateAutoSpeed(t);
	}
}
