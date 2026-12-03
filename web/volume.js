// A master and two parts relative to it, as the game's mixer has them (AudioManager's main volume over the SFX channel's
// sfxVolume): the song plays at master x musicMix, hit sounds at master x hitSoundMix (a map's _sfxVolume sets it).
// A value that is not a number counts as 0.

export const VOLUME_KEYS = ['volume', 'musicMix', 'hitSoundMix'];

export const clamp01 = v => Math.max(0, Math.min(1, isFinite(v) ? v : 0));

// `get(key)` may return a range input's string.
export function volumeLevels(get) {
	const master = clamp01(parseFloat(get('volume')));
	const music = clamp01(parseFloat(get('musicMix')));
	const hits = clamp01(parseFloat(get('hitSoundMix')));
	return {master, music, hits, song: master * music, hit: master * hits};
}

// Rounded to 0.001 so the stored text stays a short decimal (0.35, not 0.35000000000000003).
export function stepVolume(v, up, fine) {
	return Math.round(clamp01(clamp01(v) + (up ? 1 : -1) * (fine ? 0.025 : 0.05)) * 1000) / 1000;
}

// Muting saves the master, unmuting gives it back.
export function toggleMute(master, saved) {
	return saved == null ? {master: 0, saved: master} : {master: saved, saved: null};
}

export const pct = v => Math.round(v * 100) + '%';

export const volumeIcon = master => (master <= 0.001 ? 'volume-mute' : master < 0.4 ? 'volume-down' : 'volume-up');
