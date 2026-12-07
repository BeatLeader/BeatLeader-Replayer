// The compositor page (compositor.html): one canvas / device, one music clock and independent player simulations.
import { mountCompositor } from "../islands/compositor/compositor-view.svelte.ts";
import { CompositorAssets } from "./compositor/assets.ts";
import { legacyCompositor } from "./compositor/protocol.ts";
import { EmbedControl, fetchConfig, type Config } from "./embed/embed.ts";
import { HitSounds, type HitSoundsPlayer } from "./audio/hit-sounds.ts";
import init, { Compositor as GpuCompositor } from "./pkg/bsr_web.js";
import { defaults, Settings } from "./settings/settings.ts";
import { Song } from "./audio/song.ts";
import { goLive } from "./compositor/audio.ts";
import {
  configure,
  effectiveSettings,
  playerSettings,
  stop,
  transport,
} from "./compositor/control.ts";
import { errorText, report } from "./compositor/errors.ts";
import { frame } from "./compositor/frame.ts";
import { compositor, type Diagnostics } from "./compositor/state.ts";
import { state } from "./compositor/status.ts";

compositor.page = mountCompositor(document.body);
compositor.canvas = compositor.page.canvas;
const params = new URLSearchParams(location.search);
const resizeObserver = new ResizeObserver(([entry]) => {
  compositor.cssWidth = Math.max(1, entry.contentRect.width);
  compositor.cssHeight = Math.max(1, entry.contentRect.height);
});
resizeObserver.observe(compositor.canvas);

compositor.diagnostics = (window as unknown as { __bsr: Diagnostics }).__bsr = {
  compositor: true,
  frames: [],
  errors: [],
  prepared: 0,
  rendered: 0,
};
compositor.context = new (
  window.AudioContext ||
  (window as unknown as { webkitAudioContext: typeof AudioContext })
    .webkitAudioContext
)({ latencyHint: "interactive" });
compositor.song = new Song(compositor.context);
compositor.assets = new CompositorAssets();

compositor.audioSettings = new Settings({
  ...defaults(),
  volume: 1,
  musicMix: 1,
  hitSoundMix: compositor.hitVolume,
});
// one scheduler and gain for cut sounds; its player follows the audio owner
const audioPlayer = new Proxy({} as HitSoundsPlayer, {
  get:
    (_, key) =>
    (...args: unknown[]) =>
      compositor.owner && compositor.owner.ready
        ? (
            compositor.owner.player as unknown as Record<
              string | symbol,
              (...a: unknown[]) => unknown
            >
          )[key](...args)
        : undefined,
});
compositor.hitSounds = new HitSounds(
  audioPlayer,
  compositor.audioSettings,
  compositor.context,
  {
    time: () => compositor.song.currentTime(),
    speed: () => compositor.song.speed,
    playing: () =>
      !!(
        compositor.owner?.ready &&
        compositor.song.playing &&
        compositor.wantedPlaying &&
        !compositor.held &&
        !compositor.preroll
      ),
    contextTimeAt: (time: number) => compositor.song.contextTimeAt(time),
    voice: () => compositor.song.source,
  },
);

compositor.page.onAudioClick = () => {
  compositor.song.unlock();
  compositor.context.resume().then(() => {
    if (compositor.wantedPlaying && !compositor.held && compositor.started)
      compositor.song.resume();
  });
};
window.addEventListener("pagehide", () => {
  compositor.disposed = true;
  stop();
  compositor.assets.clear();
  resizeObserver.disconnect();
  compositor.context.close();
  compositor.gpu?.free();
});

const LEGACY_COMMANDS = [
  "beatkhana:replay-compositor-config",
  "beatkhana:multiview-config",
  "beatkhana:replay-compositor-transport",
];

try {
  await init();
  const created = await GpuCompositor.create(compositor.canvas);
  compositor.gpu = created;
  compositor.maxCanvas = created.gpu_device().limits.maxTextureDimension2D;
  compositor.diagnostics.gpu = created;
  compositor.diagnostics.song = compositor.song;
  compositor.diagnostics.players = compositor.players;
  let initialConfig: Config | undefined, configError: string | undefined;
  if (params.has("config")) {
    try {
      initialConfig = await fetchConfig(params.get("config")!, location.href);
    } catch (error) {
      configError = `configuration: ${errorText(error)}`;
    }
  }
  compositor.control = new EmbedControl({
    initialConfig,
    features: ["scoreBase", "viewLabels"],
    configure,
    transport,
    state,
    settings: effectiveSettings,
    playerSettings,
    goLive,
    stop,
  });
  window.addEventListener("message", (event) => {
    if (!event.data?.type?.startsWith("beatkhana:")) return;
    if (!LEGACY_COMMANDS.includes(event.data.type)) return;
    if (!compositor.control.accepts(event)) return;
    compositor.control.queue = compositor.control.queue.then(async () => {
      try {
        const adapted = legacyCompositor(event.data, location.href);
        if (adapted) await configure(adapted);
      } catch (error) {
        compositor.control.reply(event.source, {
          type: "replayx:result",
          ok: false,
          requestId: event.data.requestId || null,
          error: errorText(error),
        });
      }
    });
  });
  for (const type of [
    "beatkhana:replay-compositor-ready",
    "beatkhana:multiview-ready",
  ])
    compositor.control.emit({ type });
  requestAnimationFrame(frame);
  if (configError) {
    await compositor.control.queue;
    report(configError);
    compositor.control.emit({ type: "replayx:error", error: configError });
  }
} catch (error) {
  report(error);
}
