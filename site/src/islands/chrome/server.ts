import type { IconPaths } from "#lib/icons.ts";
import { Info } from "./details/info.svelte.ts";
import { Speed, type SpeedView } from "./playback/speed.svelte.ts";
import { Timeline } from "./playback/timeline.svelte.ts";
import type { ChromeSettings } from "./types.ts";
import { ChromeView } from "./view.svelte.ts";
import { Volume, type VolumeView } from "./playback/volume.svelte.ts";

// The settings as the page starts, before its own are read: the volume rows' defaults.
const DEFAULTS: Record<string, unknown> = {
  volume: "0.3",
  musicMix: "1",
  hitSoundMix: "0.5",
  soundDelay: 0,
};
const SETTINGS: ChromeSettings = {
  settings: DEFAULTS,
  get: (key) => DEFAULTS[key],
  set() {},
  num: (key) => parseFloat(String(DEFAULTS[key])),
  sync() {},
  onChange() {},
  shouldLoopReplays: () => false,
  exportFile() {},
  importText() {},
};

// The engine's speed view at 1x without a replay (SpeedState.view(); chrome.test.ts checks they agree): the server has
// no engine.
const preset = (value: number, active = false) => ({
  label: `${value}x`,
  value,
  modifier: false,
  title: `${value}x`,
  active,
});
export const SERVER_SPEED: SpeedView = {
  presets: [
    preset(0.5),
    preset(0.75),
    preset(1, true),
    preset(1.25),
    preset(1.5),
    preset(2),
  ],
  button: "1x",
  label: "1x",
  title: "Replay speed: 1x (- / +)",
};

// The volume's view at the defaults (the boot package's; chrome.test.ts checks they agree): the server has no package.
export const SERVER_VOLUME: VolumeView = {
  master: 0.3,
  music: 1,
  hits: 0.5,
  icon: "volume-down",
  labels: { volume: "30%", musicMix: "100%", hitSoundMix: "50%" },
  delayLabel: "0.00s",
};

// The chrome as the server renders it (src/lib/server/islands.ts): nothing loaded.
export function serverChrome(icons: IconPaths): ChromeView {
  return new ChromeView(icons, {
    speed: new Speed(
      SETTINGS,
      { setSpeed() {}, currentTime: () => 0 },
      null,
      SERVER_SPEED,
    ),
    volume: new Volume(SETTINGS, () => {}, null, SERVER_VOLUME),
    timeline: new Timeline(
      SETTINGS,
      {
        loaded: () => false,
        duration: () => 0,
        currentTime: () => 0,
        seek() {},
        hold() {},
        speed: () => 1,
        beats: () => false,
        timeToBeat: () => 0,
      },
      null,
    ),
    info: new Info(),
  });
}
