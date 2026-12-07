// The volume settings' keys and levels; free of the boot package, as the server's first paint reads the keys.

export const VOLUME_KEYS = ["volume", "musicMix", "hitSoundMix"] as const;
export type VolumeKey = (typeof VOLUME_KEYS)[number];

export interface VolumeLevels {
  master: number;
  music: number;
  hits: number;
  song: number;
  hit: number;
}

export type VolumeRules = Pick<
  typeof import("../pkg-boot/bsr_boot_web.js"),
  | "volume_levels"
  | "step_volume"
  | "stored_volume"
  | "volume_label"
  | "delay_label"
  | "volume_icon"
  | "VolumeMute"
>;

// `get(key)` may return a range input's string.
export function volumeLevels(
  rules: VolumeRules,
  get: (key: VolumeKey) => unknown,
): VolumeLevels {
  return JSON.parse(
    rules.volume_levels(
      JSON.stringify(
        Object.fromEntries(VOLUME_KEYS.map((key) => [key, get(key)])),
      ),
    ),
  );
}
