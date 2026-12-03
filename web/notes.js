// The Notes tab: note scale and the miss / bad cut / 115 highlights, viewer-only looks (off in game comparisons).
// Each highlight effect (Outline, Decal, Tint) per category has a paint: off, a color, or a cyclic gradient (a hidden
// input holding the stops; the swatch opens the editor under the row).

import {HIGHLIGHT_CATEGORIES, HIGHLIGHT_DEFAULTS, HIGHLIGHT_EFFECTS, RAINBOW} from './settings.js';

const $ = id => document.getElementById(id);

// set_note_style's paint layout: per category and effect [stop count, MAX_STOPS x rgb]
const MAX_STOPS = 8;
const PAINT_FLOATS = 1 + 3 * MAX_STOPS;
const MIN_STOPS = 2;

export const GRADIENT_PRESETS = [
	{id: 'rainbow', name: 'Rainbow', stops: RAINBOW},
	{id: 'fire', name: 'Fire', stops: '#ff2a00,#ff8c00,#ffd000'},
	{id: 'ice', name: 'Ice', stops: '#ffffff,#8fe3ff,#2f7dff'},
	{id: 'gold', name: 'Gold', stops: '#fff2a8,#ffc21a,#c27c00'},
	{id: 'neon', name: 'Neon', stops: '#ff00e1,#00f0ff'},
	{id: 'toxic', name: 'Toxic', stops: '#c8ff00,#00ff6a'},
	{id: 'sunset', name: 'Sunset', stops: '#ff3d7f,#ff9f43,#ffe66d'},
];

const KEYS = ['noteScale', 'highlightErrors', 'highlight115s', 'hlOutlineWidth', 'hlOutlineGlow', 'hlGradientSpeed', ...Object.keys(HIGHLIGHT_DEFAULTS)];

const isHex = s => /^#[0-9a-f]{6}$/i.test(s);

// '#rrggbb,...' -> at least MIN_STOPS stops, else the rainbow's.
export function parseStops(text) {
	const stops = String(text || '')
		.split(',')
		.map(s => s.trim().toLowerCase())
		.filter(isHex)
		.slice(0, MAX_STOPS);
	return stops.length >= MIN_STOPS ? stops : RAINBOW.split(',');
}

const rgb = hex => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255);

// Cyclic: the last stop runs back into the first, as drawn.
function cssGradient(stops) {
	const all = [...stops, stops[0]];
	return `linear-gradient(90deg, ${all.map((s, i) => `${s} ${((i / stops.length) * 100).toFixed(1)}%`).join(', ')})`;
}

function presetOf(stops) {
	const text = stops.join(',');
	const p = GRADIENT_PRESETS.find(x => x.stops === text);
	return p ? p.id : 'custom';
}

export class NoteStyle {
	constructor(player, settings) {
		this.player = player;
		this.settings = settings;
		this.editing = null;
		this.rows = [...document.querySelectorAll('.hlRow')].map(row => {
			const mode = row.querySelector('.hlMode');
			const key = mode.id;
			return {row, key, mode, color: $(key + 'Color'), gradient: $(key + 'Gradient'), swatch: row.querySelector('.hlSwatch')};
		});
		this.rows.forEach(r => {
			// not Settings.bind's kinds: saved on input
			[r.color, r.gradient].forEach(el =>
				el.addEventListener('input', () => {
					this.settings.settings[el.id] = el.value;
					this.settings.sync(el.id);
				})
			);
			r.gradient.dataset.defaultName = this.gradientName(HIGHLIGHT_DEFAULTS[r.gradient.id]);
			r.swatch.addEventListener('click', () => this.toggleEditor(r));
		});
		this.buildEditor();
		settings.onChange((s, key) => {
			if (key === null || KEYS.includes(key)) {
				this.refresh();
				this.apply();
			}
		});
		this.refresh();
		this.apply();
	}

	gradientName(text) {
		const id = presetOf(parseStops(text));
		const p = GRADIENT_PRESETS.find(x => x.id === id);
		return p ? p.name : 'Custom';
	}

	apply() {
		const s = this.settings;
		const scale = s.num('noteScale');
		const width = s.num('hlOutlineWidth');
		const speed = s.num('hlGradientSpeed');
		const paints = new Float32Array(HIGHLIGHT_CATEGORIES.length * HIGHLIGHT_EFFECTS.length * PAINT_FLOATS);
		HIGHLIGHT_CATEGORIES.forEach((c, ci) =>
			HIGHLIGHT_EFFECTS.forEach((e, ei) => {
				const key = `hl${e}${c}`;
				const mode = s.get(key);
				const stops = mode === 'color' ? [isHex(s.get(key + 'Color')) ? s.get(key + 'Color') : HIGHLIGHT_DEFAULTS[key + 'Color']] : mode === 'gradient' ? parseStops(s.get(key + 'Gradient')) : [];
				const at = (ci * HIGHLIGHT_EFFECTS.length + ei) * PAINT_FLOATS;
				paints[at] = stops.length;
				stops.forEach((hex, k) => paints.set(rgb(hex), at + 1 + 3 * k));
			})
		);
		this.player.set_note_style(isNaN(scale) ? 1 : scale / 100, isNaN(width) ? 3 : width, isNaN(speed) ? 0.5 : speed, !!s.get('hlOutlineGlow'), paints);
	}

	// A row is dimmed while its category is not highlighted.
	refresh() {
		const s = this.settings;
		const marked = {Miss: !!s.get('highlightErrors'), BadCut: !!s.get('highlightErrors'), 115: !!s.get('highlight115s')};
		this.rows.forEach(r => {
			const cat = r.key.replace(/^hl(Outline|Decal|Tint)/, '');
			const mode = s.get(r.key);
			r.row.dataset.mode = mode;
			r.row.classList.toggle('hlInactive', !marked[cat]);
			if (isHex(s.get(r.color.id))) r.color.value = s.get(r.color.id);
			r.gradient.value = s.get(r.gradient.id);
			r.swatch.style.background = cssGradient(parseStops(r.gradient.value));
			r.swatch.title = `${this.gradientName(r.gradient.value)} (click to edit)`;
			if (this.editing === r && mode !== 'gradient') this.closeEditor();
		});
		if (this.editing) this.fillEditor();
	}

	// One gradient editor, moved under the row being edited.
	buildEditor() {
		const ed = (this.editor = document.createElement('div'));
		ed.className = 'hlEditor';
		ed.hidden = true;
		ed.innerHTML =
			'<div class="hlEditorTop"><select class="settingSelect hlPreset" aria-label="Gradient preset"></select>' +
			'<span class="hlEditorButtons"><button type="button" class="stepButton hlRemove" title="Remove the last stop" aria-label="Remove the last stop">−</button>' +
			'<button type="button" class="stepButton hlAdd" title="Add a stop" aria-label="Add a stop">+</button>' +
			'<button type="button" class="stepButton hlDone" title="Done" aria-label="Close the gradient editor">✓</button></span></div>' +
			'<div class="hlStops"></div><div class="hlPreview" aria-hidden="true"></div>';
		this.preset = ed.querySelector('.hlPreset');
		[...GRADIENT_PRESETS, {id: 'custom', name: 'Custom'}].forEach(p => {
			const o = document.createElement('option');
			o.value = p.id;
			o.textContent = p.name;
			this.preset.appendChild(o);
		});
		this.preset.addEventListener('change', () => {
			const p = GRADIENT_PRESETS.find(x => x.id === this.preset.value);
			if (p) this.setStops(p.stops.split(','));
		});
		this.stopsEl = ed.querySelector('.hlStops');
		this.preview = ed.querySelector('.hlPreview');
		ed.querySelector('.hlAdd').addEventListener('click', () => {
			const stops = this.stops();
			if (stops.length < MAX_STOPS) this.setStops([...stops, stops[stops.length - 1]]);
		});
		ed.querySelector('.hlRemove').addEventListener('click', () => {
			const stops = this.stops();
			if (stops.length > MIN_STOPS) this.setStops(stops.slice(0, -1));
		});
		ed.querySelector('.hlDone').addEventListener('click', () => this.closeEditor());
	}

	stops() {
		return parseStops(this.editing ? this.editing.gradient.value : '');
	}

	// Dispatched as a change by hand so the input's listener saves it.
	setStops(stops) {
		const r = this.editing;
		if (!r) return;
		r.gradient.value = stops.join(',');
		r.gradient.dispatchEvent(new Event('input', {bubbles: true}));
	}

	toggleEditor(r) {
		if (this.editing === r) return this.closeEditor();
		this.editing = r;
		r.row.after(this.editor);
		this.editor.hidden = false;
		this.rows.forEach(x => x.swatch.setAttribute('aria-expanded', x === r ? 'true' : 'false'));
		this.fillEditor();
	}

	closeEditor() {
		this.editing = null;
		this.editor.hidden = true;
		this.rows.forEach(x => x.swatch.setAttribute('aria-expanded', 'false'));
	}

	fillEditor() {
		const stops = this.stops();
		this.preset.value = presetOf(stops);
		const inputs = [...this.stopsEl.querySelectorAll('input')];
		while (inputs.length < stops.length) {
			const k = inputs.length;
			const el = document.createElement('input');
			el.type = 'color';
			el.setAttribute('aria-label', `Stop ${k + 1}`);
			el.addEventListener('input', () => {
				const next = this.stops();
				next[k] = el.value;
				this.setStops(next);
			});
			this.stopsEl.appendChild(el);
			inputs.push(el);
		}
		inputs.forEach((el, k) => {
			el.hidden = k >= stops.length;
			if (k < stops.length && el.value !== stops[k]) el.value = stops[k];
		});
		this.editor.querySelector('.hlAdd').disabled = stops.length >= MAX_STOPS;
		this.editor.querySelector('.hlRemove').disabled = stops.length <= MIN_STOPS;
		this.preview.style.background = cssGradient(stops);
	}
}
