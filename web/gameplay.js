// How the map's objects move and look: the view switches, and the note jump: noteJumpType 'replay' (the replay's
// recorded jump distance, the default), 'dynamic' (the game's Dynamic: + noteJumpStartBeatOffset), 'static' (a fixed
// half jump duration, noteJumpFixedDuration s) or 'distance' (the JD slider; moving it picks this mode, ?jd= starts in
// it).

const $ = id => document.getElementById(id);
const VIEW_KEYS = ['disableJumps', 'showNoteModifierVisuals', 'movementSmoothing', 'saberOffset', 'showTreecks', 'highlightErrors', 'highlight115s'];
const JUMP_KEYS = ['noteJumpType', 'noteJumpStartBeatOffset', 'noteJumpFixedDuration'];
// Player.set_jump kinds
const JUMP_KIND = {replay: 0, dynamic: 1, static: 2, distance: 3};
// A JD change rebuilds the level's movement data (~20 ms on heavy maps): applied at most every JD_APPLY_DELAY ms while
// dragging, or only on release when the last rebuild took longer than SLOW_REBUILD (e.g. still-unoptimized code).
const JD_APPLY_DELAY = 120;
const SLOW_REBUILD = 100;

// ?jd= between 5 and 50, else none
function queryJD() {
	const v = parseFloat(new URLSearchParams(location.search).get('jd'));
	return v >= 5 && v <= 50 ? v : null;
}

export class GameView {
	constructor(player, settings) {
		this.player = player;
		this.settings = settings;
		// the URL's JD applies to the first replay only
		this.queryJD = queryJD();
		this.jdChanged = false;
		this.session = false;
		this.slider = $('jd');
		this.label = $('jdLabel');
		this.point = $('jdPoint');
		this.tick = $('jdTick');
		this.vnjsPoint = $('vnjsjdPoint');
		this.vnjsTick = $('vnjsjdTick');
		this.vnjs = null;
		this.vnjsAt = 0;
		this.slider.addEventListener('input', () => {
			const jd = this.slider.valueAsNumber;
			this.label.textContent = jd.toFixed(2);
			this.jdChanged = true;
			if (this.settings.get('noteJumpType') !== 'distance') {
				this.settings.settings.noteJumpType = 'distance';
				this.settings.sync('noteJumpType');
				this.settings.refreshInputs();
				this.showJumpOptions();
			}
			if (!this.slow) this.applyJump(JUMP_KIND.distance, jd);
		});
		this.slider.addEventListener('change', () => this.slow && this.applyJump(JUMP_KIND.distance, this.slider.valueAsNumber));
		this.point.addEventListener('click', () => {
			// the default mark sets a fixed JD at the map's default (no longer carried by the URL)
			if (!this.defaultJd) return;
			this.slider.value = this.defaultJd;
			this.label.textContent = this.defaultJd.toFixed(2);
			this.applyJump(JUMP_KIND.distance, this.defaultJd);
			this.jdChanged = false;
		});
		settings.onChange((s, key) => {
			if (key === null || VIEW_KEYS.includes(key)) this.applyView();
			if (key === null || JUMP_KEYS.includes(key)) {
				this.showJumpOptions();
				if (key !== null && this.session) this.applyJump(...this.jumpSetting());
			}
		});
		this.applyView();
		this.showJumpOptions();
	}

	applyView() {
		const s = this.settings;
		// a map preview's misses and cuts are synthetic: nothing to highlight
		const highlight = !this.preview;
		this.player.set_view(!!s.get('disableJumps'), s.get('showNoteModifierVisuals') !== false, s.num('movementSmoothing') || 0, s.num('saberOffset') || 0, !!s.get('showTreecks'), highlight && !!s.get('highlightErrors'), highlight && !!s.get('highlight115s'));
	}

	setPreview(on) {
		if (this.preview === !!on) return;
		this.preview = !!on;
		this.applyView();
	}

	// [kind, value]
	jumpSetting() {
		const s = this.settings;
		const type = s.get('noteJumpType');
		if (type === 'dynamic') return [JUMP_KIND.dynamic, s.num('noteJumpStartBeatOffset') || 0];
		if (type === 'static') return [JUMP_KIND.static, s.num('noteJumpFixedDuration') || 0.5];
		if (type === 'distance') return [JUMP_KIND.distance, this.slider.valueAsNumber || 0];
		return [JUMP_KIND.replay, 0];
	}

	showJumpOptions() {
		const type = this.settings.get('noteJumpType');
		document.querySelectorAll('.jumpOption').forEach(el => el.classList.toggle('on', el.dataset.jump === type || (el.dataset.jump === 'distance' && type === 'replay')));
	}

	// Throttled: the latest value applies when the timer fires.
	applyJump(kind, value) {
		this.pending = [kind, value];
		if (this.jdTimer) return;
		this.jdTimer = setTimeout(() => {
			this.jdTimer = null;
			if (!this.session) return;
			const t = performance.now();
			this.player.set_jump(...this.pending);
			this.slow = performance.now() - t > SLOW_REBUILD;
			this.showLabel();
		}, JD_APPLY_DELAY);
	}

	// A new load: the URL's JD for the first one, the jump setting after.
	reset(first) {
		if (first && this.queryJD) {
			this.player.set_start_jump(JUMP_KIND.distance, this.queryJD);
		} else {
			if (!first) this.queryJD = null;
			const [kind, value] = this.jumpSetting();
			// a slider distance does not carry over to another replay
			this.player.set_start_jump(kind === JUMP_KIND.distance ? JUMP_KIND.replay : kind, value);
		}
		this.session = false;
		this.slow = false;
		this.jdChanged = false;
		clearTimeout(this.jdTimer);
		this.jdTimer = null;
		this.label.textContent = '-';
		this.vnjs = null;
		this.vnjsTick.style.display = 'none';
	}

	sessionStarted() {
		this.session = true;
		const info = this.player.jump_info(0);
		if (!info.length) return;
		const [jd, defaultJd, , njsEvents] = info;
		this.defaultJd = defaultJd;
		this.njsEvents = njsEvents > 0;
		this.slider.value = jd;
		this.showLabel();
		this.tick.style.left = this.percent(defaultJd) + '%';
		this.point.textContent = defaultJd.toFixed(2);
	}

	// The label shows a set JD (an override, the replay's recorded one, a mode's); '-' for the map's own jump.
	showLabel() {
		const info = this.player.jump_info(0);
		if (!info.length) return;
		const [jd, , recorded, , override] = info;
		const type = this.settings.get('noteJumpType');
		const set = override > 0 ? override : type === 'replay' ? (recorded > 0 ? recorded : null) : jd;
		this.label.textContent = set !== null ? set.toFixed(2) : '-';
		if (type !== 'distance') this.slider.value = jd;
	}

	percent(jd) {
		const min = parseFloat(this.slider.min);
		const max = parseFloat(this.slider.max);
		return Math.max(0, Math.min(100, ((jd - min) / (max - min)) * 100));
	}

	// The effective JD mark while NJS events change it, checked every 100 ms.
	update(t, now) {
		if (!this.session || !this.njsEvents || now - this.vnjsAt < 100) return;
		this.vnjsAt = now;
		const jd = this.player.jump_info(t)[0];
		if (jd === undefined || (this.vnjs !== null && Math.abs(jd - this.vnjs) < 0.005)) return;
		this.vnjs = jd;
		this.vnjsTick.style.display = '';
		this.vnjsTick.style.left = this.percent(jd) + '%';
		this.vnjsPoint.textContent = jd.toFixed(2);
	}

	// The shared link's jd: the slider's when it was moved, else the URL's.
	urlParam() {
		if (this.jdChanged) return this.label.textContent;
		const v = new URLSearchParams(location.search).get('jd');
		return v || null;
	}
}
