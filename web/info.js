// The bar's map and player chips and the cards they expand, from whatever is known: a BeatLeader score, else the
// replay's header (+ BeatLeader /player and BeatSaver /maps/hash), and the map's own info.dat and cover. Also the
// document title and media session metadata.

import {getApiUrl, net} from './net.js';
import {icon} from './icons.js';
import {formatSeconds} from './timeline.js';
import {leaderboardId} from './leaderboard.js';

const BEATLEADER_LOGO = 'assets/logos/beatleader.svg';
const BEATSAVER_LOGO = 'assets/logos/beatsaver.png';

const $ = id => document.getElementById(id);

export function websiteUrl() {
	if (location.host.includes('beatleader.net')) return 'https://beatleader.net';
	if (location.host.includes('beatleader.com')) return 'https://beatleader.com';
	return 'https://beatleader.xyz';
}

// [name, color]
const DIFFICULTIES = {
	Easy: ['Easy', 'MediumSeaGreen'],
	Normal: ['Normal', '#59b0f4'],
	Hard: ['Hard', 'tomato'],
	Expert: ['Expert', '#bf2a42'],
	ExpertPlus: ['Expert+', '#8f48db'],
};

const MODIFIERS = {
	DA: 'Disappearing Arrows',
	FS: '"Faster Song" - song is 25% faster',
	SS: '"Slower Song" - song is 25% slower',
	SF: '"Super Fast Song" - song is 50% faster',
	GN: 'Ghost Notes',
	NA: 'No Arrows',
	NB: 'No Bombs',
	NF: 'No Fail',
	NO: 'No Obstacles(Walls)',
};

// BeatLeader's DifficultyStatus: [badge, class]
const STATUS = {1: ['Nominated', ''], 2: ['Qualified', 'ranked'], 3: ['Ranked', 'ranked']};

// BeatLeader's map types as the website shows them: [`type` bit, name, title, fg, bg, icon]
const MAP_TYPES = [
	[1, 'acc', 'Slower map suitable for high accuracy plays.', 'purple', '#80008036', 'seal.svg'],
	[2, 'tech', 'Tech map with quirky patterns', 'red', '#ff000036', 'snek.svg'],
	[4, 'midspeed', 'Medium speed map with regular patterns', 'green', '#00800036', 'midspeed.svg'],
	[8, 'speed', 'High speed map. Please warm up before playing!', 'orange', '#ffa50036', 'speed.svg'],
	[16, 'fitbeat', 'Maps that focus on moving the player with walls (mostly crouch walls, but also dodge walls)', 'purple', '#80008036', 'fitbeat.svg'],
	[32, 'linear', 'Maps with low amount of repositioning and rotation required.', 'blue', '#0000ff36', 'linear.svg'],
	[64, 'bombReset', 'Maps that contains bomb avoidances.', 'red', '#ff000036', 'bombavoidance.svg'],
];

// The website's LeaderboardStats calculateHalfJumpDuration: (60 / bpm) · half jump · njs · 2
export function defaultJumpDistance(bpm, njs, offset = 0) {
	if (!bpm || !njs) return null;
	let halfjump = 4;
	const num = 60 / bpm;
	if (njs <= 0.01) njs = 10;
	while (njs * num * halfjump > 18) halfjump /= 2;
	halfjump += offset;
	if (halfjump < 0.25) halfjump = 0.25;
	return (60 / bpm) * halfjump * njs * 2;
}

// as the website's Value component: grouped thousands, `digits` decimals
const value = (v, digits = 0) => (typeof v === 'number' && isFinite(v) ? v.toLocaleString('en-US', {minimumFractionDigits: digits, maximumFractionDigits: digits}) : '');

const esc = s =>
	String(s === undefined || s === null ? '' : s).replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'})[c]);
const num = (v, d = 2) => (typeof v === 'number' && isFinite(v) ? v.toFixed(d) : '');
const thousands = v => String(Math.round(v)).replace(/(\d)(?=(\d{3})+$)/g, '$1 ');

export class Info {
	constructor() {
		// navigate(url, event): a BeatLeader website link was clicked (the overlay mode routes it to the host page)
		this.navigate = null;
		// onPlayer(player with profileSettings | null)
		this.onPlayer = null;
		['songCard', 'playerCard'].forEach(id =>
			$(id).addEventListener('click', e => {
				const a = e.target.closest('a[data-site]');
				if (a && this.navigate && this.navigate(a.href, e)) e.preventDefault();
			})
		);
		// A card's HTML is built only when it is about to show: building it on each load step costs the cold load.
		this.stale = {songChip: false, playerChip: false};
		['songChip', 'playerChip'].forEach(id => ['pointerenter', 'pointerdown', 'focusin'].forEach(ev => $(id).addEventListener(ev, () => this.fillCard(id))));
		this.reset();
	}

	fillCard(id) {
		if (id === 'songChip') this.fetchLeaderboard();
		if (!this.stale[id]) return;
		this.stale[id] = false;
		if (id === 'songChip') this.songCard();
		else this.playerCard();
	}

	// The song BPM and the dodge / crouch wall counts, which the score does not carry, the first time the map card shows.
	fetchLeaderboard() {
		const id = this.leaderboardId;
		// a preview's card shows the map's own BPM and no score statistics
		if (!id || this.lbFor === id || this.isPreview) return;
		this.lbFor = id;
		fetch(net(`${getApiUrl()}/leaderboard/${encodeURIComponent(id)}?page=1&count=1`))
			.then(r => (r.ok ? r.json() : null))
			.then(j => {
				if (!j || this.leaderboardId !== id) return;
				const d = j.difficulty || {};
				this.lb = {bpm: j.song && j.song.bpm, stats: d.difficultyStatistics || null};
				this.cardChanged('songChip');
			})
			.catch(() => {});
	}

	cardChanged(id) {
		this.stale[id] = true;
		if ($(id).matches(':hover, .open, :focus-within')) this.fillCard(id);
	}

	reset() {
		this.song = {};
		this.isPreview = false;
		this.player = null;
		this.data = null;
		this.replay = null;
		this.sessionInfo = null;
		this.leaderboardId = null;
		this.lbLookup = null;
		this.lb = null;
		this.lbFor = null;
		this.key = null;
		this.hash = '';
		this.outdated = false;
		this.difficulty = null;
		this.mode = null;
		this.label = null;
		this.modifierText = '';
		this.coverUrl = null;
		$('songChip').classList.add('empty');
		$('playerChip').classList.add('empty');
		['songName', 'songSubTitle', 'songMode', 'songSubName', 'songMapper', 'songDifficulty', 'playerName', 'playerSub'].forEach(id => ($(id).textContent = ''));
		$('songImage').removeAttribute('src');
		$('playerAvatar').removeAttribute('src');
		$('playerCountry').removeAttribute('src');
		$('songCardBody').innerHTML = '';
		$('playerCardBody').innerHTML = '';
		this.stale.songChip = this.stale.playerChip = false;
		if (this.blobUrl) URL.revokeObjectURL(this.blobUrl);
		this.blobUrl = null;
		if (this.onPlayer) this.onPlayer(null);
	}

	score(data) {
		this.data = data;
		this.leaderboardId = data.leaderboardId;
		this.setSong({name: data.song.name, subName: data.song.subName, author: data.song.author, mapper: data.song.mapper, cover: data.song.cover, hash: data.song.hash});
		this.modifiers(data.modifiers || '');
		this.setPlayer(data.player);
	}

	// The BSOR header: the player by id unless a score gave it; the BeatSaver key always (a score gives none), its cover
	// and mapper unless a score gave them.
	replayInfo(info) {
		this.replay = info;
		if (!this.data) this.modifiers(info.modifiers || '');
		this.hash = (info.hash || '').toLowerCase().replace('custom_level_', '').substring(0, 40);
		if (!this.player && info.playerId) {
			fetch(net(`${getApiUrl()}/player/${info.playerId}`))
				.then(r => (r.ok ? r.json() : null))
				.then(p => p && !this.player && this.setPlayer(p))
				.catch(() => {});
		}
		if (!this.key && this.hash.length === 40) {
			const hash = this.hash;
			fetch(net(`https://api.beatsaver.com/maps/hash/${hash}`))
				.then(r => (r.ok ? r.json() : null))
				.then(d => {
					if (!d || this.hash !== hash) return;
					this.key = d.id;
					const v = (d.versions || []).find(v => v.hash.toLowerCase() === hash) || (d.versions || [])[0];
					this.setSong({cover: this.song.cover ? undefined : v && v.coverURL, mapper: this.song.mapper || (d.metadata && d.metadata.levelAuthorName)});
					this.render();
				})
				.catch(() => {});
		}
		this.render();
	}

	preview({name, mapper, hash}) {
		this.isPreview = true;
		this.setSong({name: name || undefined, mapper: mapper || undefined});
		if (hash) this.replayInfo({hash, modifiers: ''});
		else this.render();
		this.previewLeaderboard();
	}

	// The map's info.dat: song names unless a score named them.
	session(s, mode, difficulty) {
		this.sessionInfo = s;
		this.mode = mode;
		this.difficulty = difficulty || s.difficulty;
		this.label = s.difficultyLabel || null;
		this.setSong({name: this.song.name || s.songName, subName: this.song.subName || s.songSubName, author: this.song.author || s.songAuthor, mapper: this.song.mapper || s.mapper});
		this.previewLeaderboard();
	}

	// A map preview's card links the played difficulty's leaderboard once the hash and the difficulty are known.
	previewLeaderboard() {
		if (!this.isPreview || this.leaderboardId || this.hash.length !== 40 || !this.difficulty || !this.mode) return;
		const key = `${this.hash}|${this.difficulty}|${this.mode}`;
		if (this.lbLookup === key) return;
		this.lbLookup = key;
		leaderboardId(this.hash, this.difficulty, this.mode)
			.then(id => {
				if (!id || this.lbLookup !== key) return;
				this.leaderboardId = id;
				this.cardChanged('songChip');
			})
			.catch(() => {});
	}

	// Used only when nothing else gave a cover.
	mapCover(bytes) {
		if (this.song.cover || !bytes || !bytes.length) return;
		const png = bytes[0] === 0x89 && bytes[1] === 0x50;
		this.blobUrl = URL.createObjectURL(new Blob([bytes], {type: png ? 'image/png' : 'image/jpeg'}));
		this.setSong({cover: this.blobUrl});
	}

	// A BeatSaver zip whose URL lacks the replay's hash is another map version.
	mapSource(zipUrl) {
		this.outdated = !!zipUrl && zipUrl.includes('beatsaver') && !!this.hash && !zipUrl.toLowerCase().includes(this.hash);
		this.render();
	}

	modifiers(text) {
		this.modifierText = text || '';
		this.render();
	}

	setSong(song) {
		Object.keys(song).forEach(k => song[k] !== undefined && song[k] !== null && song[k] !== '' && (this.song[k] = song[k]));
		this.updateTitle();
		this.render();
	}

	setPlayer(p) {
		this.player = p;
		this.updateTitle();
		this.render();
		if (this.onPlayer) this.onPlayer(p);
	}

	songLink() {
		if (this.leaderboardId) return [`${websiteUrl()}/leaderboard/global/${this.leaderboardId}`, true];
		if (this.key) return [`https://beatsaver.com/maps/${this.key}`, false];
		return null;
	}

	playerLink() {
		const p = this.player;
		return p ? `${websiteUrl()}/u/${p.alias || p.id}` : null;
	}

	render() {
		this.renderSong();
		this.renderPlayer();
	}

	renderSong() {
		const s = this.song;
		if (!s.name) return;
		const chip = $('songChip');
		chip.classList.remove('empty');
		if (s.cover && $('songImage').getAttribute('src') !== s.cover) $('songImage').src = s.cover;
		$('songName').textContent = s.name;
		chip.title = '';
		const diff = DIFFICULTIES[this.difficulty];
		const badge = $('songDifficulty');
		badge.textContent = diff ? diff[0] : this.difficulty || '';
		badge.style.backgroundColor = diff ? diff[1] : '';
		$('songSubTitle').textContent = s.subName || '';
		$('songMode').textContent = this.mode && this.mode !== 'Standard' ? this.mode : '';
		$('songSubName').textContent = s.author || '';
		$('songMapper').innerHTML = s.mapper ? `${icon('pen')}<span>${esc(s.mapper)}</span>` : '';
		$('songMapper').title = s.mapper ? `Mapped by ${s.mapper}` : '';
		this.cardChanged('songChip');
	}

	songCard() {
		const s = this.song;
		const diff = DIFFICULTIES[this.difficulty];
		const d = this.data && this.data.difficulty;
		const link = this.songLink();
		const title = link ? `<a href="${esc(link[0])}" target="_blank" rel="noopener"${link[1] ? ' data-site' : ''}>${esc(s.name)}</a>` : esc(s.name);
		const badges = [];
		if (diff || this.difficulty) badges.push(`<span class="badge" style="background:${diff ? diff[1] : ''}">${esc(diff ? diff[0] : this.difficulty)}</span>`);
		if (this.mode && this.mode !== 'Standard') badges.push(`<span class="badge">${esc(this.mode)}</span>`);
		if (this.label) badges.push(`<span class="badge" title="${esc(this.label)}">${esc(this.label)}</span>`);
		if (d && d.stars > 0) badges.push(`<span class="badge" title="BeatLeader stars">${icon('star')} ${num(d.stars)}</span>`);
		if (d && STATUS[d.status]) badges.push(`<span class="badge ${STATUS[d.status][1]}">${STATUS[d.status][0]}</span>`);
		if (this.outdated) badges.push('<span class="badge warn" title="The map was updated and differs from the one the play was made on">Different map version</span>');
		const types = d && d.type ? MAP_TYPES.filter(t => d.type & t[0]) : [];
		const typeBadges = types.map(([, name, title, fg, bg, file]) => `<span class="mapType" style="border-color:${fg};background-color:${bg}" title="${esc(name)}: ${esc(title)}"><img src="assets/maptypes/${file}" alt="${esc(name)}" /></span>`);
		const stats = this.mapStats(d);
		const lines = [];
		if (s.mapper) lines.push(`Mapped by <b>${esc(s.mapper)}</b>`);
		const links = [];
		if (this.leaderboardId) links.push(`<a href="${esc(`${websiteUrl()}/leaderboard/global/${this.leaderboardId}`)}" target="_blank" rel="noopener" data-site><img class="linkLogo" src="${BEATLEADER_LOGO}" alt="" /> Leaderboard</a>`);
		if (this.key) links.push(`<a href="https://beatsaver.com/maps/${esc(this.key)}" target="_blank" rel="noopener"><img class="linkLogo" src="${BEATSAVER_LOGO}" alt="" /> BeatSaver</a>`);
		$('songCardBody').innerHTML =
			`<div class="cardHead">${s.cover ? `<img src="${esc(s.cover)}" alt="" />` : ''}<div><div class="cardTitle">${title}</div>` +
			`<div class="cardSub">${esc([s.subName, s.author].filter(Boolean).join(' · '))}</div><div class="cardBadges">${typeBadges.join('')}${badges.join('')}</div></div></div>` +
			(stats.length ? `<div class="mapStats">${stats.join('')}</div>` : '') +
			(lines.length ? `<div class="cardLines">${lines.map(l => `<div>${l}</div>`).join('')}</div>` : '') +
			(links.length ? `<div class="cardLinks">${links.join('')}</div>` : '');
	}

	// As the website's leaderboard page lists them (order, formats, shown when set); without a BeatLeader score from the
	// map's info.
	mapStats(d) {
		const si = this.sessionInfo || {};
		const out = [];
		const ic = file => `<span class="statIcon" style="--icon:url('assets/maptypes/${file}')"></span>`;
		const part = (label, v, title = '') => (v === '' ? null : `<span${title ? ` title="${esc(title)}"` : ''}>${label}<b>${esc(v)}</b></span>`);
		const after = (v, label, title) => (v === '' ? null : `<span${title ? ` title="${esc(title)}"` : ''}><b>${esc(v)}</b> ${label}</span>`);
		const line = (lead, ...parts) => {
			const p = parts.filter(Boolean);
			if (p.length) out.push(`<div class="mapStat">${lead}${p.join('<span class="sep">|</span>')}</div>`);
		};
		const duration = d && d.duration ? d.duration : si.songDuration;
		if (duration) line(icon('clock'), part('Duration: ', formatSeconds(duration)));
		const notes = d ? d.notes : si.notes;
		if (notes) line(ic('notecount.svg'), part('Notes: ', value(notes)), d && d.nps ? after(value(d.nps, 2), 'NPS', 'Notes per second') : null);
		const bpm = (this.lb && this.lb.bpm) || si.bpm;
		if (bpm) line(ic('metronome-solid.svg'), part('BPM: ', value(bpm)), d && d.peakSustainedEBPM ? after(value(d.peakSustainedEBPM), 'peak EBPM', 'Peak sustained effective BPM') : null);
		const njs = d ? d.njs : si.njs;
		if (njs) {
			const offset = d ? (d.noteJumpStartBeatOffset ?? 0) : (si.njsOffset ?? 0);
			const jd = defaultJumpDistance(bpm, njs, offset);
			line(ic('njs.svg'), part('NJS: ', value(njs, 2)), Number.isFinite(jd) ? after(value(jd, 2), 'default JD', `Default map jump distance (${value(offset, 2)} offset)`) : null);
		}
		if (d && d.bombs) line(icon('bomb'), part('Bombs: ', value(d.bombs)));
		if (d && d.chains) line(icon('link'), part('Chain links: ', value(d.chains)));
		if (d && d.sliders) line(ic('arcs.svg'), part('Arcs: ', value(d.sliders)));
		if (d && d.walls) {
			const st = this.lb && this.lb.stats;
			line(ic('obstacle.svg'), part('Obstacles: ', value(d.walls)), st && st.crouchWalls ? part('Crouch: ', value(st.crouchWalls), 'How many walls that require squatting to pass in a map') : null, st && st.dodgeWalls ? part('Dodge: ', value(st.dodgeWalls), 'How many walls that require moving side to side to pass in a map') : null);
		}
		if (d && (d.linearPercentage || d.multiRating))
			line(
				ic('linear-solid.svg'),
				d.linearPercentage ? part('Linearity: ', value(d.linearPercentage * 100, 2) + '%', 'How linear the map is (ie. what is the fraction of the map notes on the same line)') : null,
				d.multiRating ? part('Multi Hits: ', value(d.multiRating * 100, 2) + '%', 'Percentage of multi note hits in a map') : null
			);
		return out;
	}

	shownPlayer() {
		return this.player || (this.replay && this.replay.playerName ? {name: this.replay.playerName, id: this.replay.playerId} : null);
	}

	renderPlayer() {
		const p = this.shownPlayer();
		if (!p) return;
		const chip = $('playerChip');
		chip.classList.remove('empty');
		const avatar = $('playerAvatar');
		if (p.avatar && avatar.getAttribute('src') !== p.avatar) {
			avatar.style.visibility = '';
			avatar.onerror = () => (avatar.style.visibility = 'hidden');
			avatar.src = p.avatar;
		}
		$('playerName').textContent = p.name || '';
		if (p.country) {
			$('playerCountry').src = `assets/flags/${p.country.toLowerCase()}.png`;
			$('playerCountry').title = p.country;
		}
		const sc = this.data;
		const acc = sc ? sc.accuracy : null;
		$('playerSub').textContent = acc ? (acc * 100).toFixed(2) + '%' + (sc.pp > 0 ? ' · ' + num(sc.pp) + 'pp' : '') : p.rank ? '#' + p.rank : '';
		this.cardChanged('playerChip');
	}

	playerCard() {
		const p = this.shownPlayer();
		const sc = this.data;
		const link = this.playerLink();
		const name = link ? `<a href="${esc(link)}" target="_blank" rel="noopener" data-site>${esc(p.name)}</a>` : esc(p.name);
		const rank = [];
		if (p.country) rank.push(`<img class="flag" src="assets/flags/${esc(p.country.toLowerCase())}.png" alt="" /> ${esc(p.country)}`);
		if (p.rank) rank.push(`#${thousands(p.rank)}`);
		if (p.countryRank) rank.push(`#${thousands(p.countryRank)} ${esc(p.country || '')}`);
		if (p.pp > 0) rank.push(`${num(p.pp)}pp`);
		const badges = [];
		const mods = this.modifierText ? this.modifierText.split(',').filter(Boolean) : [];
		mods.forEach(m => badges.push(`<span class="badge" title="${esc(MODIFIERS[m] || 'Modifier ' + m)}">${esc(m)}</span>`));
		if (sc && sc.fullCombo) badges.push('<span class="badge ranked">FC</span>');
		if (this.replay && this.replay.leftHanded) badges.push('<span class="badge">Left-handed</span>');
		const stats = [];
		const stat = (label, value, cls = '') => value !== '' && value !== undefined && value !== null && stats.push(`<div class="stat ${cls}"><b>${esc(value)}</b><span>${label}</span></div>`);
		if (sc) {
			stat('Accuracy', (sc.accuracy * 100).toFixed(2) + '%');
			stat('PP', sc.pp > 0 ? num(sc.pp) : '-', 'pp');
			stat('Rank', sc.rank ? '#' + thousands(sc.rank) : '');
			stat('Score', thousands(sc.modifiedScore || sc.baseScore || 0));
			stat('FC accuracy', sc.fcAccuracy ? (sc.fcAccuracy * 100).toFixed(2) + '%' : '');
			stat('Max combo', sc.maxCombo || '');
			stat('Misses', sc.missedNotes, sc.missedNotes ? 'bad' : 'good');
			stat('Bad cuts', sc.badCuts, sc.badCuts ? 'bad' : 'good');
			if (sc.bombCuts) stat('Bombs', sc.bombCuts, 'bad');
			if (sc.wallsHit) stat('Walls', sc.wallsHit, 'bad');
			stat('Pauses', sc.pauses);
		} else if (this.replay) {
			stat('Score', this.replay.score ? thousands(this.replay.score) : '');
		}
		const lines = [];
		if (sc && sc.timeset) {
			const date = new Date(parseInt(sc.timeset) * 1000);
			if (!isNaN(date)) lines.push(`Played <b>${esc(date.toLocaleDateString(undefined, {year: 'numeric', month: 'short', day: 'numeric'}))}</b>`);
		}
		if (this.replay) {
			const hmd = String(this.replay.hmd || '').replace(/""/g, ' ').replace(/"/g, '').trim();
			if (hmd) lines.push(`On <b>${esc(hmd)}</b>`);
			if (this.replay.gameVersion) lines.push(`Beat Saber ${esc(this.replay.gameVersion.split('_')[0])}${this.replay.platform ? ' · ' + esc(this.replay.platform) : ''}`);
		}
		const links = [];
		if (link) links.push(`<a href="${esc(link)}" target="_blank" rel="noopener" data-site>${icon('user')} Profile</a>`);
		$('playerCardBody').innerHTML =
			`<div class="cardHead">${p.avatar ? `<img class="round" src="${esc(p.avatar)}" alt="" />` : ''}<div><div class="cardTitle">${name}</div>` +
			`<div class="cardSub">${rank.join(' · ')}</div>${badges.length ? `<div class="cardBadges">${badges.join('')}</div>` : ''}</div></div>` +
			(stats.length ? `<div class="stats">${stats.join('')}</div>` : '') +
			(lines.length ? `<div class="cardLines">${lines.map(l => `<div>${l}</div>`).join('')}</div>` : '') +
			(links.length ? `<div class="cardLinks">${links.join('')}</div>` : '');
	}

	// What the overlay tells the host page about the replay playing.
	summary() {
		const p = this.player;
		return {
			song: this.song.name ? {name: this.song.name, subName: this.song.subName || '', author: this.song.author || '', mapper: this.song.mapper || '', cover: this.song.cover && !this.song.cover.startsWith('blob:') ? this.song.cover : '', hash: this.song.hash || this.hash || ''} : null,
			player: p ? {id: p.id, name: p.name, avatar: p.avatar || '', country: p.country || ''} : null,
			difficulty: this.difficulty || null,
			mode: this.mode || null,
			leaderboardId: this.leaderboardId || null,
			accuracy: this.data ? this.data.accuracy : null,
			pp: this.data ? this.data.pp : null,
		};
	}

	// "Expert+", with a characteristic other than Standard after it.
	difficultyText() {
		const diff = DIFFICULTIES[this.difficulty];
		const name = diff ? diff[0] : this.difficulty || '';
		return name && this.mode && this.mode !== 'Standard' ? `${name} ${this.mode}` : name;
	}

	// The page's title and description, and the media session's metadata.
	updateTitle() {
		const s = this.song;
		if (!s.name) return;
		const name = this.player ? this.player.name : '';
		const diff = this.difficultyText();
		let album = name;
		if (this.isPreview) {
			const title = ['Map preview', s.name, diff, s.mapper].filter(Boolean).join(' | ');
			pageMeta(title, `Map preview of ${s.name}${s.author ? ' by ' + s.author : ''}${diff ? ', ' + diff : ''}${s.mapper ? ', mapped by ' + s.mapper : ''}: every note cut on its beat in Beat Saber's environment, in the browser.`);
			album = ['Map preview', diff, s.mapper].filter(Boolean).join(' · ');
		} else {
			pageMeta(`Replay | ${name} | ${s.name}`, `${name ? name + "'s" : 'A'} Beat Saber replay of ${s.name}${s.author ? ' by ' + s.author : ''}${diff ? ', ' + diff : ''}${s.mapper ? ', mapped by ' + s.mapper : ''}.`);
		}
		if (!window.MediaMetadata || !navigator.mediaSession) return;
		const key = [s.name, s.subName, s.author, album, s.cover, this.isPreview].join('\n');
		if (key === this.mediaKey) return;
		this.mediaKey = key;
		navigator.mediaSession.metadata = new MediaMetadata({title: s.name, artist: (this.isPreview ? s.author || s.subName : s.subName) || '', album, artwork: s.cover ? [{src: s.cover}] : []});
	}
}

export const DEFAULT_TITLE = 'Beat Saber web replays';
const DEFAULT_DESCRIPTION = 'Beat Saber replays and map previews in the browser.';

// The title and the description meta tags (og / twitter too); no arguments: the start page's. Link previews come from
// BeatLeader's server, which crawlers get instead of this page.
export function pageMeta(title = DEFAULT_TITLE, description = DEFAULT_DESCRIPTION) {
	document.title = title;
	const set = (attr, key, value) => {
		let el = document.head.querySelector(`meta[${attr}="${key}"]`);
		if (!el) {
			el = document.createElement('meta');
			el.setAttribute(attr, key);
			document.head.appendChild(el);
		}
		if (el.getAttribute('content') !== value) el.setAttribute('content', value);
	};
	set('name', 'description', description);
	set('property', 'og:title', title);
	set('property', 'og:description', description);
	set('name', 'twitter:title', title);
	set('name', 'twitter:description', description);
}
