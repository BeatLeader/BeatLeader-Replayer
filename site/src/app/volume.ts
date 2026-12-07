// The volume settings' keys and the shape of their levels: a master and two parts relative to it (the song at master x
// musicMix, hit sounds at master x hitSoundMix). The rules are crates/bsr-shell-core's volume, run through the boot
// package (./boot-pkg.ts); this module stays free of it, as the server's first paint reads the keys.

export const VOLUME_KEYS = ['volume', 'musicMix', 'hitSoundMix'] as const;
export type VolumeKey = (typeof VOLUME_KEYS)[number];

export interface VolumeLevels {
	master: number;
	music: number;
	hits: number;
	song: number;
	hit: number;
}

// the boot package's volume rules, passed in by the page's modules (the server renders without them)
export type VolumeRules = Pick<typeof import('./pkg-boot/bsr_boot_web.js'), 'volume_levels' | 'step_volume' | 'stored_volume' | 'volume_label' | 'delay_label' | 'volume_icon' | 'VolumeMute'>;

// `get(key)` may return a range input's string.
export function volumeLevels(rules: VolumeRules, get: (key: VolumeKey) => unknown): VolumeLevels {
	return JSON.parse(rules.volume_levels(JSON.stringify(Object.fromEntries(VOLUME_KEYS.map(key => [key, get(key)])))));
}
