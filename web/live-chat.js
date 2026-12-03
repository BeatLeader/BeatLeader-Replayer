// The live chat's state (protocol v2 section 2, v2.1 2.4-2.9): messages in seq order (history on join, catch-up after a
// reconnect by afterSeq, live `chat` events), deletions (hidden, as the server no longer returns them), the pinned
// message, settings, the poll, the viewer (`you`), the channel's info (fetched after a join only when its infoVersion
// differs), message parts from the server's ranges, quizzes and the request queue. Pure.

export const MAX_MESSAGES = 500;
export const MAX_TEXT = 500;

// PROTOCOL 2.2: broadcaster > moderator > vip > viewer > anonymous; an admin moderates everywhere.
const RANK = {anonymous: 0, viewer: 1, vip: 2, moderator: 3, broadcaster: 4};

export function rankOf(user) {
	if (!user) return 0;
	return RANK[user.role] || 0;
}

export function youRank(you) {
	if (!you || !you.id) return 0;
	return you.admin ? 5 : rankOf(you);
}

export function mayUse(you, minRole) {
	return youRank(you) >= (RANK[minRole || 'viewer'] || 1);
}

// The commands the viewer may use whose name or an alias starts with `prefix` ('!' alone: all), in the server's order;
// `alias`: the alias that matched or null.
export function commandMatches(commands, you, prefix) {
	const p = String(prefix || '!').toLowerCase();
	const out = [];
	for (const c of commands || []) {
		if (!c || !c.name || !mayUse(you, c.minRole)) continue;
		if (c.name.startsWith(p)) out.push({...c, alias: null});
		else {
			const a = (c.aliases || []).find(x => x.startsWith(p));
			if (a) out.push({...c, alias: a});
		}
	}
	return out;
}

// What the composer's caret is in: a command word at the text's start ({kind: 'command', query: '!bs', start, end}), an
// @mention being typed ({kind: 'mention', query: the text after the @ (names may hold spaces), start, end}), or null.
export function composeContext(text, caret = text.length) {
	const before = String(text || '').slice(0, caret);
	const cmd = /^!([a-z0-9_]{0,24})$/i.exec(before);
	if (cmd) return {kind: 'command', query: before.toLowerCase(), start: 0, end: caret};
	// the last @ that starts a word, with at most 32 characters and no newline after it
	const at = before.lastIndexOf('@');
	if (at < 0 || (at > 0 && /[\p{L}\p{N}_]/u.test(before[at - 1]))) return null;
	const query = before.slice(at + 1);
	if (query.length > 32 || /[\n@]/.test(query) || /^\s/.test(query)) return null;
	return {kind: 'mention', query, start: at, end: caret};
}

// [start, end) replaced by `insert` and a space (unless one follows).
export function insertAt(text, start, end, insert) {
	const rest = text.slice(end);
	const sep = rest.startsWith(' ') ? '' : ' ';
	const out = text.slice(0, start) + insert + sep + rest;
	return {text: out, caret: start + insert.length + sep.length};
}

// A channel emote wins over a global one of the same code (PROTOCOL 2.7).
export function emoteIndex(info) {
	const byCode = new Map();
	const byId = new Map();
	for (const e of (info && info.globalEmotes) || []) {
		byCode.set(e.code, e);
		byId.set(e.id, e);
	}
	for (const e of (info && info.emotes) || []) {
		byCode.set(e.code, e);
		byId.set(e.id, e);
	}
	return {byCode, byId};
}

// A message's text in parts from the server's ranges (PROTOCOL 2.1: UTF-16 offsets, end exclusive): {text},
// {mention: {userId, name}, me}, {emote}. Ranges that overlap a taken one, fall outside the text or name an unknown
// emote stay text. A message without `mentions` (a v2 server) gets v2's @name reading (textParts).
export function messageParts(m, {youId = null, youName = null, emotes = null} = {}) {
	const text = String((m && m.text) || '');
	if (!m || !Array.isArray(m.mentions)) {
		return textParts(text, youName).map(p => (p.mention ? {mention: {userId: null, name: p.mention}, me: p.me} : p));
	}
	const ranges = [];
	for (const r of m.mentions) ranges.push({start: r.start, end: r.end, mention: r});
	for (const r of m.emotes || []) {
		const e = emotes && (emotes.byId.get(r.id) || emotes.byCode.get(r.code));
		if (e) ranges.push({start: r.start, end: r.end, emote: e});
	}
	ranges.sort((a, b) => a.start - b.start);
	const parts = [];
	let at = 0;
	for (const r of ranges) {
		if (!(Number.isInteger(r.start) && Number.isInteger(r.end)) || r.start < at || r.end <= r.start || r.end > text.length) continue;
		if (r.start > at) parts.push({text: text.slice(at, r.start)});
		if (r.mention) parts.push({mention: {userId: r.mention.userId, name: text.slice(r.start + 1, r.end)}, me: !!youId && r.mention.userId === youId});
		else parts.push({emote: r.emote});
		at = r.end;
	}
	if (at < text.length) parts.push({text: text.slice(at)});
	return parts;
}

export function mentionsYou(m, you) {
	if (!m || !you || !you.id) return false;
	if (Array.isArray(m.mentions)) return m.mentions.some(r => r.userId === you.id);
	return mentions(m.text || '', you.name);
}

// The bot's answers to the viewer's commands count too (PROTOCOL 2.1).
export function repliesToYou(m, you) {
	return !!(m && m.replyTo && you && you.id && m.replyTo.userId === you.id);
}

// [{text} | {link: url}]
export function linkParts(text) {
	const parts = [];
	const re = /https?:\/\/[^\s<>"']+[^\s<>"'.,;:!?)\]}]/g;
	let at = 0;
	for (let m; (m = re.exec(text)); ) {
		if (m.index > at) parts.push({text: text.slice(at, m.index)});
		parts.push({link: m[0]});
		at = m.index + m[0].length;
	}
	if (at < text.length) parts.push({text: text.slice(at)});
	return parts;
}

// null: the streamer's pick
export function difficultyLabel(d) {
	if (!d) return 'Any';
	return d === 'ExpertPlus' ? 'Expert+' : d;
}

// m:ss (h:mm:ss from an hour)
export function lengthText(s) {
	s = Math.max(0, Math.round(+s || 0));
	return s >= 3600 ? `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}` : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

// PROTOCOL 2.6: a BeatSaver key or link
export function requestKey(input) {
	const t = String(input || '').trim();
	if (/^[0-9a-f]{1,6}$/i.test(t)) return t.toLowerCase();
	const m = /(?:beatsaver\.com\/(?:maps|beatmap)\/|bsaber\.com\/songs\/|beatsaver:\/\/)([0-9a-f]{1,6})\b/i.exec(t);
	return m ? m[1].toLowerCase() : null;
}

// 'voting', 'closed' (the answer waits), 'revealed', 'cancelled'; a plain poll: 'poll'.
export function quizPhase(p) {
	if (!p || p.kind !== 'quiz') return 'poll';
	if (p.status === 'active') return 'voting';
	return p.status === 'closed' || p.status === 'revealed' || p.status === 'cancelled' ? p.status : 'closed';
}

export function canModerate(you) {
	return !!you && (you.admin || rankOf(you) >= RANK.moderator);
}

export function canSetRoles(you) {
	return !!you && (you.admin || you.role === 'broadcaster');
}

// A lower rank; an admin over anyone but an admin.
export function outranks(you, target) {
	if (!you || !target) return false;
	if (target.admin) return false;
	return (you.admin ? 5 : rankOf(you)) > rankOf(target);
}

// v2's @name reading: @ and the name's characters up to a space; trailing punctuation stays text. `me`: the viewer's
// name.
export function textParts(text, me) {
	const parts = [];
	const re = /@([^\s@]{1,40})/g;
	const mine = me ? me.toLowerCase().replace(/\s+/g, '') : null;
	let at = 0;
	for (let m; (m = re.exec(text)); ) {
		let name = m[1];
		const trail = /[.,!?:;)\]}'"]+$/.exec(name);
		if (trail) name = name.slice(0, -trail[0].length);
		if (!name) continue;
		if (m.index > at) parts.push({text: text.slice(at, m.index)});
		parts.push({mention: name, me: !!mine && name.toLowerCase() === mine});
		at = m.index + 1 + name.length;
	}
	if (at < text.length) parts.push({text: text.slice(at)});
	return parts;
}

export function mentions(text, me) {
	return textParts(text, me).some(p => p.me);
}

// `name`: the streamer's
export function errorText(e, name = 'the streamer') {
	const wait = s => (s >= 60 ? `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}` : `${s} s`);
	const after = e && e.retryAfter ? wait(Math.ceil(e.retryAfter)) : null;
	switch (e && e.code) {
		case 'login_required':
			return 'Log in on BeatLeader to chat.';
		case 'rate_limited':
			return after ? `You're sending too fast: wait ${after}.` : "You're sending too fast.";
		case 'slow_mode':
			return after ? `Slow mode: you can send again in ${after}.` : 'Slow mode is on.';
		case 'duplicate':
			return 'You just sent that.';
		case 'banned':
			return /BeatLeader/i.test(e.error || '') ? "You're banned on BeatLeader: you can watch, not chat." : "You're banned from this chat: you can still watch.";
		case 'timeout':
			return after ? `You're timed out for ${after}.` : "You're timed out.";
		case 'chat_disabled':
			return 'The chat is off.';
		case 'friends_only':
			return `Only ${name}'s friends can chat right now.`;
		case 'supporters_only':
			return 'Only supporters can chat right now.';
		case 'links_not_allowed':
			return "Links aren't allowed in this chat.";
		case 'too_long':
			return `Messages can be up to ${MAX_TEXT} characters.`;
		case 'not_found':
			return e.action === 'chat' ? 'The message you replied to is gone.' : e.action === 'vote' ? 'That poll has ended.' : "That isn't there any more.";
		case 'not_allowed':
			return "You can't do that here.";
		case 'poll_active':
			return 'A poll is already running.';
		case 'already_voted':
			return 'You voted already.';
		case 'emote_only':
			return 'Emote-only mode: send emotes only.';
		case 'limit_reached':
			return e.error || 'The limit is reached.';
		case 'requests_disabled':
			return 'Requests are off in this channel.';
		case 'queue_closed':
			return 'The request queue is closed.';
		case 'queue_full':
		case 'request_limit':
		case 'cooldown':
		case 'already_queued':
		case 'recently_played':
		case 'blocked':
		case 'map_rejected':
			return e.error ? e.error.replace(/([^.!?])$/, '$1.') : "That map can't be requested.";
		case 'request_banned':
			return "You can't request maps in this channel.";
		case 'map_not_found':
			return e.error ? `No such map: ${e.error}.` : 'No such map on BeatSaver.';
		case 'not_joined':
		case 'closed':
			return 'Not connected: reconnecting...';
		case 'timeout_request':
		case 'bad_request':
			return e.error || "That didn't work.";
		default:
			return (e && e.error) || "That didn't work.";
	}
}

// state.you.cantChatReason; null when they can.
export function cantChatText(you, name = 'the streamer', now = Date.now()) {
	if (!you || you.canChat) return null;
	switch (you.cantChatReason) {
		case 'login':
			return 'Log in on BeatLeader to chat and vote.';
		case 'banned':
			return "You're banned from this chat: you can still watch.";
		case 'globalBan':
			return "You're banned on BeatLeader: you can watch, not chat.";
		case 'timeout': {
			const s = you.timeoutUntil ? Math.max(0, Math.ceil((you.timeoutUntil - now) / 1000)) : 0;
			return s ? `You're timed out for ${s >= 60 ? Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0') : s + ' s'}.` : "You're timed out.";
		}
		case 'disabled':
			return 'The chat is off.';
		case 'friendsOnly':
			return `Only ${name}'s friends can chat right now.`;
		case 'supportersOnly':
			return 'Only supporters can chat right now.';
		default:
			return "You can't chat right now.";
	}
}

export class ChatModel {
	constructor() {
		this.reset();
	}

	reset() {
		this.messages = [];
		this.byId = new Map();
		this.settings = {enabled: true, slowMode: 0, friendsOnly: false, supportersOnly: false, linksAllowed: false};
		this.pinned = null;
		this.poll = null;
		this.you = null;
		this.hasMore = false;
		// chatHistory's afterSeq on a reconnect
		this.lastSeq = 0;
		this.version = 0;
		// info, queue, leaderboard: null until fetched
		this.features = [];
		this.info = null;
		this.infoVersion = null;
		this.emotes = emoteIndex(null);
		this.queue = null;
		this.quizResults = new Map();
		this.leaderboard = null;
	}

	// The join's state. `fresh`: another server epoch (the history is gone). True when the channel's info must be
	// fetched (its version differs from the copy held: PROTOCOL 2.9).
	state(msg, fresh = false) {
		if (fresh) {
			this.messages = [];
			this.byId.clear();
			this.lastSeq = 0;
		}
		const c = msg.chat || {};
		if (c.settings) this.settings = {...this.settings, ...c.settings};
		this.pinned = c.pinned || null;
		this.poll = c.poll || null;
		this.you = msg.you || null;
		this.features = Array.isArray(msg.features) ? msg.features : [];
		this.version++;
		const v = msg.channel ? msg.channel.infoVersion : undefined;
		return typeof v === 'number' && v !== this.infoVersion;
	}

	// a v2.1 feature: "quiz", "requests", "commands", "emotes", "about", "upNext", "mentions"
	has(name) {
		return this.features.includes(name);
	}

	// a `channelInfo` reply or event
	setInfo(info) {
		if (!info) return;
		this.info = {about: info.about || {description: '', links: []}, commands: info.commands || [], emotes: info.emotes || [], globalEmotes: info.globalEmotes || [], requests: info.requests || null};
		this.infoVersion = typeof info.version === 'number' ? info.version : this.infoVersion;
		this.emotes = emoteIndex(this.info);
		this.version++;
	}

	// a `queue` reply or event
	setQueue(q) {
		this.queue = q ? {enabled: !!q.enabled, open: !!q.open, current: q.current || null, items: q.items || [], history: q.history || [], totalDuration: q.totalDuration || 0} : null;
		this.version++;
	}

	// the viewer's own, on a reveal
	quizResult(r) {
		if (!r || !r.pollId) return;
		this.quizResults.set(r.pollId, r);
		this.version++;
	}

	setLeaderboard(lb) {
		this.leaderboard = lb ? {entries: lb.entries || [], you: lb.you || null} : null;
		this.version++;
	}

	myRequests() {
		const you = this.you;
		if (!this.queue || !you || !you.id) return [];
		return this.queue.items.filter(i => i.requestedBy && i.requestedBy.id === you.id);
	}

	// The last page on a first join, what came after lastSeq on a reconnect.
	historyRequest() {
		return this.lastSeq > 0 ? {afterSeq: this.lastSeq, limit: 100} : {limit: 50};
	}

	// chatHistory: merged in by id, in seq order.
	history(msg) {
		for (const m of msg.messages || []) this.insert(m);
		if (!this.lastSeq) this.hasMore = !!msg.hasMore;
		this.trim();
		this.version++;
	}

	add(message) {
		if (!message || !message.id) return false;
		const added = this.insert(message);
		this.trim();
		this.version++;
		return added;
	}

	insert(m) {
		if (this.byId.has(m.id)) return false;
		this.byId.set(m.id, m);
		const list = this.messages;
		let k = list.length;
		while (k > 0 && list[k - 1].seq > m.seq) k--;
		list.splice(k, 0, m);
		if (typeof m.seq === 'number') this.lastSeq = Math.max(this.lastSeq, m.seq);
		return true;
	}

	trim() {
		while (this.messages.length > MAX_MESSAGES) this.byId.delete(this.messages.shift().id);
	}

	remove(pred) {
		const before = this.messages.length;
		this.messages = this.messages.filter(m => {
			if (!pred(m)) return true;
			this.byId.delete(m.id);
			return false;
		});
		if (this.messages.length !== before) this.version++;
		return before - this.messages.length;
	}

	// a deleted pinned message: the server sends `pinned` null too
	deleted(messageId) {
		return this.remove(m => m.id === messageId);
	}

	userCleared(userId) {
		return this.remove(m => m.user && m.user.id === userId);
	}

	cleared() {
		this.pinned = null;
		return this.remove(() => true);
	}

	setPinned(message) {
		this.pinned = message || null;
		this.version++;
	}

	setSettings(s) {
		this.settings = {...this.settings, ...s};
		this.version++;
	}

	setYou(you) {
		this.you = you;
		this.version++;
	}

	// the viewer's vote is kept for the same poll
	setPoll(p) {
		const mine = this.poll && p && this.poll.id === p.id ? this.poll.myVote : null;
		this.poll = p ? {...p, myVote: p.myVote !== undefined && p.myVote !== null ? p.myVote : mine} : null;
		this.version++;
	}

	voted(pollId, option) {
		if (this.poll && this.poll.id === pollId) {
			this.poll = {...this.poll, myVote: option};
			this.version++;
		}
	}

	// Live: every message. Watching back `recordingId` at song time `t`: its messages up to t, and how many came later.
	visible({live = true, recordingId = null, t = 0} = {}) {
		if (live) return {list: this.messages, later: 0};
		const rec = this.messages.filter(m => m.recordingId === recordingId && typeof m.songTime === 'number');
		const list = rec.filter(m => m.songTime <= t);
		// later: that recording's messages past t, and every message after its last one
		const lastSeq = rec.length ? rec[rec.length - 1].seq : Infinity;
		return {list, later: rec.length - list.length + this.messages.filter(m => m.seq > lastSeq).length};
	}

	// the timeline's chat marks
	marks(recordingId) {
		return this.messages.filter(m => m.recordingId === recordingId && typeof m.songTime === 'number').map(m => m.songTime);
	}
}
