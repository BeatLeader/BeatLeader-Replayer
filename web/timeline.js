// The timeline on the bottom bar's top edge: seeking, the buffered part, and on hover the accuracy graph (or the map
// view's spectrogram) raised above the track, with the markers moving from the track's edge to their accuracy.
// Per frame only the playhead's width is written, and only when it changed.

const $ = id => document.getElementById(id);

// '1:01', '4:03:59'; precise adds milliseconds.
export function formatSeconds(time, precise) {
	if (!isFinite(time) || time < 0) time = 0;
	const hrs = ~~(time / 3600);
	const mins = ~~((time % 3600) / 60);
	const secs = ~~time % 60;
	let ret = '';
	if (hrs > 0) ret += '' + hrs + ':' + (mins < 10 ? '0' : '');
	ret += '' + mins + ':' + (secs < 10 ? '0' : '');
	ret += '' + secs;
	if (precise) ret += '.' + String(Math.round((time - Math.floor(time)) * 1000)).padStart(3, '0');
	return ret;
}

// Shift + wheel comes as a horizontal scroll in some browsers (Chrome on Windows).
export function wheelSeekTime(t, e, speed) {
	const d = e.deltaY || (e.shiftKey ? e.deltaX : 0);
	return t - (d / (e.shiftKey ? 4000 : 356)) * Math.max(speed, 0.01);
}

export const MARKER_TYPES = ['pause', 'fail', 'start', 'maxStreak', 'miss', 'badCut', 'wall', 'bomb'];
// "Start and fail" is one setting
const MARKER_SETTING = {start: 'failMarkers'};

// CSS px: the curve between TOP and GRAPH_H - BOTTOM
const GRAPH_H = 84;
const TOP = 18;
const BOTTOM = 8;
const MARKER_REST = 10;
// longer than ui.css's 160 ms sink-out transition
const LEAVE_MS = 260;

function markerText(m) {
	switch (m.type) {
		case 'pause':
			return `Pause at ${formatSeconds(m.time)} for ${formatSeconds(parseInt(m.duration))}`;
		case 'fail':
			return `Failed at ${formatSeconds(m.time)}`;
		case 'start':
			return `Started at ${formatSeconds(m.time)}`;
		case 'maxStreak':
			return `${m.count} streak of 115s at ${formatSeconds(m.time)}`;
		case 'miss':
			return `Miss at ${formatSeconds(m.time)}`;
		case 'badCut':
			return `Bad cut at ${formatSeconds(m.time)}`;
		case 'wall':
			return `Wall hit at ${formatSeconds(m.time)}`;
		case 'bomb':
			return `Bomb hit at ${formatSeconds(m.time)}`;
		default:
			return `Event at ${formatSeconds(m.time)}`;
	}
}

// the first [time, ...] entry with time > t
function upperIndex(list, t) {
	let lo = 0;
	let hi = list.length;
	while (lo < hi) {
		const mid = (lo + hi) >> 1;
		if (list[mid][0] > t) hi = mid;
		else lo = mid + 1;
	}
	return lo;
}

// about three lines over an accuracy span (percent)
function gridStep(span) {
	for (const s of [0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 25]) if (span / s <= 4) return s;
	return 50;
}

const ready = img => img && img.complete && img.naturalWidth;

export class Timeline {
	// actions: {loaded(), duration(), currentTime(), seek(t), speed()}
	constructor(player, settings, actions) {
		this.player = player;
		this.settings = settings;
		this.actions = actions;
		this.el = $('timeline');
		this.track = $('timelineTrack');
		this.playhead = $('playhead');
		this.knob = $('timelineKnob');
		this.buffered = $('timelineBuffered');
		this.graph = $('timelineGraph');
		this.base = $('timelineCanvas');
		this.played = $('timelinePlayedCanvas');
		this.playedClip = $('timelinePlayedClip');
		this.overlay = $('timelineOverlay');
		this.markersCanvas = $('timelineMarkers');
		this.label = $('timelineHover');
		this.data = null;
		this.notes = [];
		this.markers = [];
		this.range = [0, 100];
		this.width = 0;
		this.percent = -1;
		this.hoverX = null;
		this.down = false;
		this.bufferedKey = '';
		// no measure() here: it would force a layout during the load; the observer's first callback sizes it
		window.addEventListener('resize', () => this.measure());
		new ResizeObserver(() => this.measure()).observe(this.el);
		this.setupPointer();
		loadMarkerImages().then(() => this.drawMarkers());
	}

	shown(m) {
		return !!this.settings.get(MARKER_SETTING[m.type] || m.type + 'Markers');
	}

	measure() {
		const w = Math.round(this.el.getBoundingClientRect().width);
		const dpr = window.devicePixelRatio || 1;
		if (!w || (w === this.width && dpr === this.dpr)) return;
		this.width = w;
		this.dpr = dpr;
		this.el.style.setProperty('--track-w', w + 'px');
		this.drawGraphs();
		this.drawMarkers();
		this.percent = -1;
		this.setProgress(this.actions.currentTime(), this.actions.duration());
	}

	// The map view's spectrogram canvas in place of the accuracy graph; null: none.
	setSpectrum(image) {
		this.spectrum = image;
		this.drawGraphs();
	}

	reset() {
		this.spectrum = null;
		this.data = null;
		this.notes = [];
		this.markers = [];
		this.percent = -1;
		this.setProgress(0, 0);
		this.setBuffered(null);
		for (const c of [this.base, this.played, this.overlay, this.markersCanvas]) c.getContext('2d').clearRect(0, 0, c.width, c.height);
	}

	// Player.timeline() JSON: {accuracy: [[time, 0..1]...], markers: [{type, time, accuracy, ...}]}
	setData(data) {
		this.data = data;
		const duration = this.actions.duration();
		this.notes = data.accuracy.map(([t, a]) => [t, a * 100]);
		let min = 100;
		let max = 0;
		this.notes.forEach(([, a]) => ((min = Math.min(min, a)), (max = Math.max(max, a))));
		if (!this.notes.length) [min, max] = [0, 100];
		// a little air above and below the curve
		const pad = Math.max(0.15, (max - min) * 0.08);
		this.range = [Math.max(0, min - pad), Math.min(100, max + pad)];
		if (this.range[1] - this.range[0] < 0.5) this.range = [Math.max(0, this.range[1] - 0.5), this.range[1]];
		this.markers = data.markers.filter(m => MARKER_TYPES.includes(m.type)).map(m => ({...m, frac: duration > 0 ? m.time / duration : 0}));
		this.drawGraphs();
		this.drawMarkers();
	}

	y(acc) {
		const [lo, hi] = this.range;
		return TOP + (1 - (acc - lo) / (hi - lo || 1)) * (GRAPH_H - TOP - BOTTOM);
	}

	x(t) {
		const d = this.actions.duration();
		return d > 0 ? (t / d) * this.width : 0;
	}

	prepare(canvas, h) {
		const dpr = this.dpr || 1;
		canvas.width = Math.max(1, Math.round(this.width * dpr));
		canvas.height = Math.round(h * dpr);
		canvas.style.width = this.width + 'px';
		canvas.style.height = h + 'px';
		const ctx = canvas.getContext('2d');
		ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
		ctx.clearRect(0, 0, this.width, h);
		return ctx;
	}

	// The unplayed and the played graph; the played one shows through the clip at the playhead.
	drawGraphs() {
		if (!this.width) return;
		const base = this.prepare(this.base, GRAPH_H);
		const played = this.prepare(this.played, GRAPH_H);
		if (this.spectrum) {
			// dimmed past the playhead
			const y0 = 6;
			const h = GRAPH_H - BOTTOM + 2 - y0;
			for (const [ctx, alpha] of [
				[base, 0.5],
				[played, 1],
			]) {
				ctx.imageSmoothingEnabled = true;
				ctx.globalAlpha = alpha;
				ctx.drawImage(this.spectrum, 0, y0, this.width, h);
				ctx.globalAlpha = 1;
			}
			this.drawOverlay();
			return;
		}
		if (!this.notes.length) return;
		const [lo, hi] = this.range;
		const step = gridStep(hi - lo);
		base.font = '600 10px system-ui, -apple-system, Segoe UI, sans-serif';
		base.textBaseline = 'bottom';
		for (let v = Math.ceil(lo / step) * step; v <= hi + 1e-6; v += step) {
			const y = Math.round(this.y(v)) + 0.5;
			base.strokeStyle = 'rgba(255, 255, 255, 0.08)';
			base.lineWidth = 1;
			base.beginPath();
			base.moveTo(0, y);
			base.lineTo(this.width, y);
			base.stroke();
			const text = (step < 1 ? v.toFixed(1) : v.toFixed(0)) + '%';
			base.fillStyle = 'rgba(0, 0, 0, 0.55)';
			base.fillText(text, 5, y - 1);
			base.fillStyle = 'rgba(255, 255, 255, 0.55)';
			base.fillText(text, 4, y - 2);
		}
		// the first note's accuracy held from the start, the last one's to the end
		const path = () => {
			const p = new Path2D();
			p.moveTo(0, this.y(this.notes[0][1]));
			for (const [t, a] of this.notes) p.lineTo(this.x(t), this.y(a));
			p.lineTo(this.width, this.y(this.notes[this.notes.length - 1][1]));
			return p;
		};
		const line = path();
		const area = new Path2D(line);
		area.lineTo(this.width, GRAPH_H - BOTTOM + 2);
		area.lineTo(0, GRAPH_H - BOTTOM + 2);
		area.closePath();
		const draw = (ctx, fill, stroke) => {
			ctx.fillStyle = fill;
			ctx.fill(area);
			ctx.lineJoin = 'round';
			ctx.lineCap = 'round';
			ctx.lineWidth = 1.5;
			ctx.strokeStyle = stroke;
			ctx.stroke(line);
		};
		draw(base, 'rgba(255, 255, 255, 0.09)', 'rgba(255, 255, 255, 0.75)');
		draw(played, 'rgba(232, 49, 125, 0.24)', '#f0478e');
		this.drawOverlay();
	}

	// The markers at rest on the track's top edge.
	drawMarkers() {
		if (!this.width) return;
		const ctx = this.prepare(this.markersCanvas, 14);
		for (const m of this.markers) {
			if (!this.shown(m)) continue;
			const img = MARKER_IMAGES.normal[m.type];
			if (!ready(img)) continue;
			ctx.drawImage(img, m.frac * this.width - MARKER_REST / 2, 7 - MARKER_REST / 2, MARKER_REST, MARKER_REST);
		}
		this.drawOverlay();
	}

	// CSS px in the graph's box; y null: any height
	markersNear(x, y, rx, ry) {
		return this.markers.filter(m => this.shown(m) && Math.abs(m.frac * this.width - x) < rx && (y === null || Math.abs(this.y(m.accuracy * 100) - y) < ry));
	}

	// The cursor, the next note's point and the markers on the raised graph.
	drawOverlay() {
		if (!this.width) return;
		const ctx = this.prepare(this.overlay, GRAPH_H);
		const x = this.hoverX;
		const near = x === null ? [] : this.markersNear(x, null, 4, 0);
		for (const m of this.markers) {
			if (!this.shown(m)) continue;
			const hovered = near.includes(m);
			const img = (hovered ? MARKER_IMAGES.hover : MARKER_IMAGES.normal)[m.type];
			if (!ready(img)) continue;
			const size = hovered ? 16 : 11;
			ctx.drawImage(img, m.frac * this.width - size / 2, this.y(m.accuracy * 100) - size / 2, size, size);
		}
		if (x === null) return;
		ctx.strokeStyle = 'rgba(255, 255, 255, 0.55)';
		ctx.lineWidth = 1;
		ctx.beginPath();
		ctx.moveTo(Math.round(x) + 0.5, 4);
		ctx.lineTo(Math.round(x) + 0.5, GRAPH_H);
		ctx.stroke();
		const note = this.nextNote(x);
		if (note) {
			const nx = this.x(note[0]);
			const ny = this.y(note[1]);
			ctx.fillStyle = '#fff';
			ctx.beginPath();
			ctx.arc(nx, ny, 3.5, 0, Math.PI * 2);
			ctx.fill();
			ctx.strokeStyle = 'rgba(232, 49, 125, 0.9)';
			ctx.lineWidth = 2;
			ctx.stroke();
		}
	}

	nextNote(x) {
		const d = this.actions.duration();
		if (!this.notes.length || !(d > 0)) return null;
		const i = upperIndex(this.notes, (x / this.width) * d);
		return i < this.notes.length ? this.notes[i] : null;
	}

	updateLabel(x) {
		const d = this.actions.duration();
		if (x === null || !(d > 0) || !this.actions.loaded()) {
			this.label.classList.remove('timelineHoverActive');
			return;
		}
		const seconds = (x / this.width) * d;
		const beats = this.actions.beats ? this.actions.beats() : false;
		let html = `<b>${formatSeconds(seconds, beats)}</b>`;
		if (this.spectrum) html += `  <span class="dim">beat ${this.player.time_to_beat(seconds).toFixed(2)}</span>`;
		const note = this.nextNote(x);
		if (note) {
			if (beats) html += `  <span class="dim">beat ${this.player.time_to_beat(note[0]).toFixed(3)}</span>`;
			html += `  ${note[1].toFixed(2)}%`;
		}
		const near = this.markersNear(x, null, 4, 0);
		if (near.length) html += '\n' + near.map(markerText).join('\n');
		// the map view's bookmarks under the cursor
		const extra = this.extraLabel ? this.extraLabel(x) : '';
		if (extra) html += '\n' + extra;
		this.label.innerHTML = html;
		const w = this.label.offsetWidth || 120;
		const left = Math.max(w / 2 - 2, Math.min(this.width - w / 2 + 2, x));
		this.label.style.left = left + 'px';
		this.label.classList.add('timelineHoverActive');
	}

	hover(x) {
		clearTimeout(this.leaveTimer);
		this.hoverX = x;
		this.drawOverlay();
		this.updateLabel(x);
	}

	// The graph sinks out (ui.css) with the cursor still drawn; the cursor goes once it is hidden.
	leave() {
		clearTimeout(this.leaveTimer);
		this.hoverX = null;
		this.updateLabel(null);
		this.leaveTimer = setTimeout(() => this.hoverX === null && this.drawOverlay(), LEAVE_MS);
	}

	setupPointer() {
		const el = this.el;
		const xOf = e => Math.max(0, Math.min(this.width, e.clientX - el.getBoundingClientRect().left));
		const timeAt = x => (x / (this.width || 1)) * this.actions.duration();
		const seek = t => this.actions.seek(Math.max(0, Math.min(this.actions.duration(), t)));
		let activeTimer = null;
		el.addEventListener('pointerdown', e => {
			if (!this.actions.loaded() || e.button > 0) return;
			el.setPointerCapture(e.pointerId);
			this.down = true;
			clearTimeout(activeTimer);
			el.classList.add('active');
			const x = xOf(e);
			// a marker on the raised graph seeks to its time - 0.3
			const rect = this.graph.getBoundingClientRect();
			const gy = e.clientY - rect.top;
			const marker = e.pointerType === 'mouse' && gy >= 0 && gy <= GRAPH_H ? this.markersNear(x, gy, 7.5, 7.5)[0] : null;
			seek(marker ? (marker.time >= 0.3 ? marker.time - 0.3 : 0) : timeAt(x));
			this.hover(x);
		});
		el.addEventListener('pointermove', e => {
			const x = xOf(e);
			if (this.down && this.actions.loaded()) seek(timeAt(x));
			if (e.pointerType === 'mouse' || this.down) this.hover(x);
		});
		const up = e => {
			if (!this.down) return;
			this.down = false;
			try {
				el.releasePointerCapture(e.pointerId);
			} catch (err) {}
			// touch: the graph stays a moment after the finger lifts
			activeTimer = setTimeout(() => {
				el.classList.remove('active');
				if (e.pointerType !== 'mouse') this.leave();
			}, e.pointerType === 'mouse' ? 0 : 700);
		};
		el.addEventListener('pointerup', up);
		el.addEventListener('pointercancel', up);
		el.addEventListener('mouseleave', () => !this.down && this.leave());
		el.addEventListener(
			'wheel',
			e => {
				e.preventDefault();
				e.stopPropagation();
				if (!this.actions.loaded()) return;
				seek(wheelSeekTime(this.actions.currentTime(), e, this.actions.speed()));
			},
			{passive: false}
		);
	}

	setProgress(t, d) {
		const p = d > 0 ? Math.max(0, Math.min(1, t / d)) : 0;
		const percent = Math.round(p * 100000) / 1000;
		if (percent === this.percent) return;
		this.percent = percent;
		this.playhead.style.width = percent + '%';
		this.knob.style.left = percent + '%';
		this.playedClip.style.width = percent + '%';
	}

	// The playable prefix while files stream, as a fraction of the duration; null: everything is in.
	setBuffered(fraction, title = '') {
		const key = fraction === null ? 'done' : `${Math.round(fraction * 1000)}|${title}`;
		if (key === this.bufferedKey) return;
		this.bufferedKey = key;
		this.buffered.classList.toggle('done', fraction === null);
		if (fraction !== null) this.buffered.style.width = (Math.max(0, Math.min(1, fraction)) * 100).toFixed(2) + '%';
		this.track.title = title;
	}
}

const MARKER_IMAGES = {normal: {}, hover: {}};
let markerLoad = null;
function loadMarkerImages() {
	if (!markerLoad) {
		const loads = [];
		MARKER_TYPES.forEach(type =>
			[['normal', ''], ['hover', '-hover']].forEach(([set, suffix]) => {
				const img = new Image();
				loads.push(new Promise(r => ((img.onload = r), (img.onerror = r))));
				img.src = `assets/img/${type}-timeline${suffix}.png`;
				MARKER_IMAGES[set][type] = img;
			})
		);
		markerLoad = Promise.all(loads);
	}
	return markerLoad;
}
