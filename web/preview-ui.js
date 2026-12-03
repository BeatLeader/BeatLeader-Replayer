// The map preview's controls: the difficulty chip (opens the difficulty / characteristic picker) and the Notes toggle
// in the Map view tab: Auto-cut, Pass-through or the game's Zen Mode. The picker opens by itself when the URL named no
// difficulty or one the map lacks (not in a stream's view).
import {icon} from './icons.js';
import {normalizeDifficulty, DIFFICULTIES} from './query.js';

const NAMES = {ExpertPlus: 'Expert+'};
const DIFFICULTY_COLORS = {Easy: '#3cb371', Normal: '#59b0f4', Hard: '#ff6347', Expert: '#bf2a42', ExpertPlus: '#8f48db'};

export function difficultyName(d) {
	const n = normalizeDifficulty(d);
	return NAMES[n] || n || d || '';
}

// The characteristics' icons: BeatLeader's website's own (beatleader-website public/assets/Characteristics, GPL-3.0 as
// that repository), drawn as a mask in the text's colour. Other characteristics get the cube.
const CHARACTERISTIC_ICONS = {
	standard: 'standard',
	onesaber: 'onesaber',
	noarrows: 'noarrows',
	'90degree': '90degree',
	'360degree': '360degree',
	lightshow: 'lightshow',
	lawless: 'lawless',
	legacy: 'legacy',
	generated90degree: 'generated90degree',
	generated360degree: 'generated360degree',
	horizontalstandard: 'horizontalstandard',
	inversestandard: 'inversestandard',
	invertedstandard: 'invertedstandard',
	verticalstandard: 'verticalstandard',
	rhythmgamestandard: 'rhythmgamestandard',
	'standard-pinkplay_controllable': 'standard-controllable-icon',
	'onesaber-pinkplay_controllable': 'onesaber-controllable-icon',
	'lawless-pinkplay_controllable': 'lawless-controllable-icon',
	rebeat_standard: 'rebeatstandard',
	rebeat_onesaber: 'rebeatonesaber',
	rebeat_noarrows: 'rebeatnoarrows',
	rebeat_90degree: 'rebeat90degree',
	rebeat_360degree: 'rebeat360degree',
	rebeat_lawless: 'rebeatlawless',
	rebeat_lightshow: 'rebeatlightshow',
};

// Any case; null for one without.
export function characteristicIcon(name) {
	const file = CHARACTERISTIC_ICONS[String(name || '').toLowerCase()];
	return file ? `assets/characteristics/${file}.svg` : null;
}

export function modeIcon(name) {
	const file = characteristicIcon(name);
	return file ? `<span class="modeIcon" style="--icon: url('${file}')" aria-hidden="true"></span>` : icon('cube');
}

export class PreviewUi {
	// actions: {difficulty(mode, difficulty), notes(choice), notesChoice(), mapViewTab(on)}; choice 'cut' | 'pass' | 'zen'
	constructor(actions, {stream = false} = {}) {
		this.stream = stream;
		this.actions = actions;
		this.sets = null;
		this.pick = null;
		const chips = document.getElementById('infoChips');
		const chip = (this.chip = document.createElement('div'));
		chip.id = 'previewChip';
		chip.className = 'chip previewChip';
		chip.hidden = true;
		chip.innerHTML = `<span class="previewBadge">${modeIcon(null)}</span><span class="chipText"><span class="chipTitle">Difficulty</span><span class="chipSub"><button type="button" id="previewDifficulty" class="previewDifficulty" aria-haspopup="dialog" aria-expanded="false" title="Difficulty and characteristic"></button></span></span>`;
		this.badge = chip.querySelector('.previewBadge');
		const toggle = (this.toggle = document.createElement('div'));
		toggle.id = 'previewNotes';
		toggle.className = 'segmented previewNotes';
		toggle.setAttribute('role', 'group');
		toggle.setAttribute('aria-label', 'Notes');
		toggle.innerHTML =
			'<button type="button" data-notes="cut" title="Every note cut perfectly on its beat">Auto-cut</button><button type="button" data-notes="pass" title="The notes fly past untouched, as misses do">Pass-through</button><button type="button" data-notes="zen" title="The game\'s Zen Mode: no notes, bombs, chains, arcs or walls; the light show alone">Zen Mode</button>';
		chips.append(chip);
		document.getElementById('mapViewNotesRow').appendChild(toggle);
		const picker = (this.picker = document.createElement('div'));
		picker.id = 'previewPicker';
		picker.className = 'previewPicker';
		picker.setAttribute('role', 'dialog');
		picker.setAttribute('aria-label', 'Difficulty');
		picker.hidden = true;
		document.body.appendChild(picker);
		this.button = chip.querySelector('#previewDifficulty');
		// the whole chip: on a phone only its badge shows
		chip.addEventListener('click', e => {
			e.stopPropagation();
			this.open(this.picker.hidden);
		});
		chip.style.cursor = 'pointer';
		toggle.addEventListener('click', e => {
			const b = e.target.closest('button[data-notes]');
			if (!b) return;
			this.actions.notes(b.dataset.notes);
			this.renderToggle();
		});
		picker.addEventListener('click', e => {
			const b = e.target.closest('button[data-mode]');
			if (!b) return;
			this.open(false);
			if (this.pick && b.dataset.mode === this.pick.characteristic && b.dataset.difficulty === this.pick.difficulty) return;
			this.actions.difficulty(b.dataset.mode, b.dataset.difficulty);
		});
		picker.addEventListener('keydown', e => {
			if (e.key === 'Escape') {
				e.stopPropagation();
				this.open(false);
				this.button.focus();
			}
		});
		document.addEventListener('pointerdown', e => {
			if (!this.picker.hidden && !this.picker.contains(e.target) && !this.chip.contains(e.target)) this.open(false);
		});
		window.addEventListener('resize', () => !this.picker.hidden && this.place());
	}

	// `on`: a map preview loads (else a replay); `mapView`: the load is in the map view (a preview, or a replay opened
	// from its leaderboard).
	load(on, mapView = on) {
		this.active = !!on;
		document.body.classList.toggle('previewMode', this.active);
		document.body.classList.toggle('mapViewReplay', !this.active && !!mapView);
		this.chip.hidden = !this.active;
		if (this.actions.mapViewTab) this.actions.mapViewTab(!!mapView);
		this.sets = null;
		this.pick = null;
		this.button.textContent = '';
		this.setBadge(null);
		this.open(false);
		this.renderToggle();
	}

	map(info) {
		if (info.difficulty && !this.pick) this.button.textContent = difficultyName(info.difficulty);
		if (info.mode && !this.pick) this.setBadge(info.mode);
	}

	difficulties(sets, pick) {
		this.sets = sets;
		this.pick = pick;
		this.button.textContent = `${difficultyName(pick.difficulty)}${sets.length > 1 || pick.characteristic !== 'Standard' ? ' · ' + pick.characteristic : ''}`;
		this.setBadge(pick.characteristic);
		this.render();
		if (!pick.requested && !this.stream) this.open(true);
	}

	setBadge(name) {
		const key = name || '';
		if (key === this.badgeFor) return;
		this.badgeFor = key;
		this.badge.innerHTML = modeIcon(name);
		this.badge.title = name || '';
	}

	renderToggle() {
		const choice = this.actions.notesChoice();
		this.toggle.querySelectorAll('button').forEach(b => b.setAttribute('aria-pressed', String(b.dataset.notes === choice)));
		document.querySelectorAll('.mapViewZenOnly').forEach(el => (el.hidden = choice !== 'zen'));
	}

	// One grid for every characteristic, a column per difficulty, so each difficulty sits in the same column in every row.
	// No flex layout inside a <button>.
	render() {
		const sets = this.sets || [];
		const cols = pickerColumns(sets);
		this.columns = cols.length;
		const head = '<div class="previewPickerTitle">Difficulty</div>';
		const rows = sets
			.map(set => {
				const buttons = set.difficulties
					.map(d => {
						const n = normalizeDifficulty(d.difficulty) || d.difficulty;
						const on = this.pick && this.pick.characteristic === set.characteristic && this.pick.difficulty === d.difficulty;
						const color = DIFFICULTY_COLORS[n] || '#888';
						const title = d.label ? `${difficultyName(d.difficulty)}: ${d.label}` : '';
						return `<button type="button" class="previewDiff${on ? ' on' : ''}" style="--diff: ${color}; grid-column: ${cols.indexOf(n) + 1}" data-mode="${esc(set.characteristic)}" data-difficulty="${esc(d.difficulty)}" aria-pressed="${on}"${title ? ` title="${esc(title)}"` : ''}><span class="previewDiffName">${esc(difficultyName(d.difficulty))}</span>${d.label ? `<small>${esc(d.label)}</small>` : ''}</button>`;
					})
					.join('');
				return `<div class="previewSet" role="group" aria-label="${esc(set.characteristic)}"><div class="previewSetName">${modeIcon(set.characteristic)}<span>${esc(set.characteristic)}</span></div><div class="previewDiffs" style="grid-template-columns: repeat(${cols.length}, minmax(0, 1fr))">${buttons}</div></div>`;
			})
			.join('');
		this.picker.innerHTML = head + rows;
	}

	open(on) {
		if (on && !(this.sets && this.sets.length)) on = false;
		this.picker.hidden = !on;
		this.button.setAttribute('aria-expanded', String(!!on));
		if (on) {
			this.place();
			const current = this.picker.querySelector('.previewDiff.on') || this.picker.querySelector('button');
			if (current) current.focus({preventScroll: true});
		}
	}

	// At the chip's left, inside the viewport (the vertical placement is ui.css's).
	place() {
		const r = this.chip.getBoundingClientRect();
		// ~104 px a column, 300-520 px
		const w = Math.min(Math.max(300, 26 + (this.columns || 3) * 104), 520, window.innerWidth - 16);
		this.picker.style.width = w + 'px';
		this.picker.style.left = Math.max(8, Math.min(r.width > 0 ? r.left : 16, window.innerWidth - w - 8)) + 'px';
	}
}

// Every difficulty the sets have, normalized, in the game's order; unknown names after them in first-seen order.
export function pickerColumns(sets) {
	const seen = [];
	for (const set of sets || []) for (const d of set.difficulties || []) {
		const n = normalizeDifficulty(d.difficulty) || d.difficulty;
		if (!seen.includes(n)) seen.push(n);
	}
	const rank = n => (DIFFICULTIES.includes(n) ? DIFFICULTIES.indexOf(n) : DIFFICULTIES.length);
	return seen.map((n, i) => [n, i]).sort((a, b) => rank(a[0]) - rank(b[0]) || a[1] - b[1]).map(x => x[0]);
}

function esc(s) {
	return String(s).replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]);
}
