// The chrome's state as its components draw it; in the browser Ui (ui/ui.svelte.ts) extends it with what acts.
import type { IconPaths } from "#lib/icons.ts";
import type {
  IntroSkipView,
  RandomReplayView,
} from "../../app/chrome/extras.ts";
import type { ChipId } from "./details/info-types.ts";
import type { Info } from "./details/info.svelte.ts";
import type { MapLeaderboard } from "./map-view/leaderboard.svelte.ts";
import type { MapEdit } from "./map-view/map-edit.svelte.ts";
import type { Camera } from "../../app/settings/camera.ts";
import type { ClipTool } from "../clip/clip.svelte.ts";
import type { InspectTool } from "../inspect/inspect.svelte.ts";
import type { MapTools } from "./map-view/map-tools.ts";
import type { Overlay } from "./overlay/overlay.svelte.ts";
import type { PreviewUi } from "./preview/preview.svelte.ts";
import type { Speed } from "./playback/speed.svelte.ts";
import type { Timeline } from "./playback/timeline.svelte.ts";
import type { Volume } from "./playback/volume.svelte.ts";

export type PopoverId = "speedControl" | "volumeControl";
export type OverlayMode = "expanded" | "collapsed" | "closed";

export interface BarElements {
  controls: HTMLElement;
  corner: HTMLElement;
  details: HTMLElement;
  barRow: HTMLElement;
  barLeft: HTMLElement;
  barMid: HTMLElement;
  barRight: HTMLElement;
  infoChips: HTMLElement;
  menu: HTMLElement;
}

interface ChromeParts {
  speed: Speed;
  volume: Volume;
  timeline: Timeline;
  info: Info;
}

const objectName = (n: string) => (n === "decor" ? "decorative walls" : n);

export class ChromeView {
  // hydrated: the states the page's scripts set from then on show (the server's markup is the page's before them)
  mounted = $state(false);
  challengeLoaded = $state(false);
  // the play button shows pause
  playing = $state(false);
  // the replay is shown but its scene or song still loads: a play press starts it once they are in
  waiting = $state(false);
  // format_seconds(0)
  progress = $state("0:00");
  total = $state("-:--");
  // the current beat (Time in beats), '' when not shown
  beat = $state("");
  popover = $state<PopoverId | null>(null);
  // the chip a touch opened
  openChip = $state<ChipId | null>(null);
  settingsOpen = $state(false);
  menuOpen = $state(false);
  // the context menu's "Add to playlist": logged in, a BeatLeader replay playing
  addToPlaylistShown = $state(false);
  menuX = $state(0);
  menuY = $state(0);
  appLinks = $state(true);
  // the bar's hidden objects / Zen Mode pill
  hiddenNames = $state<string[]>([]);
  hiddenZen = $state(false);
  hiddenAll = $state(false);
  // the song and player chips sit in the bar (else in the top left corner)
  chipsInBar = $state(false);
  timeCentered = $state(false);
  fullscreen = $state(false);
  mapView = $state(false);
  rotationMode = $state(false);
  follow360 = $state(false);
  backToPreviewShown = $state(false);
  overlayMode = $state<OverlayMode>("expanded");
  // the map view's parts, registered by their own modules
  preview = $state<PreviewUi | null>(null);
  leaderboard = $state<MapLeaderboard | null>(null);
  mapEdit = $state<MapEdit | null>(null);
  mapTools = $state<MapTools | null>(null);
  camera = $state<Camera | null>(null);
  clip = $state<ClipTool | null>(null);
  inspect = $state<InspectTool | null>(null);
  overlay: Overlay | null = null;
  readonly introView: IntroSkipView = $state({ kind: "" });
  readonly randomView: RandomReplayView = $state({
    shown: false,
    cover: "",
    playerName: "",
    songName: "",
    href: "#",
    countdown: "",
  });

  readonly hiddenText = $derived.by(() => {
    const names = this.hiddenNames;
    const list = this.hiddenAll
      ? "All objects"
      : names
          .map((n, i) =>
            i
              ? objectName(n)
              : objectName(n)[0].toUpperCase() + objectName(n).slice(1),
          )
          .join(", ");
    const parts: string[] = [];
    if (this.hiddenZen) parts.push("Zen Mode");
    if (names.length) parts.push(`${list} hidden`);
    return parts.join(" · ");
  });
  readonly hiddenTitle = $derived(
    (this.hiddenZen
      ? "The map preview plays in Zen Mode (Map view tab). "
      : "") +
      (this.hiddenNames.length
        ? `Not drawn: ${this.hiddenNames.map(objectName).join(", ")} (Player tab, Objects; for this page only).`
        : "") +
      " Click to change.",
  );

  readonly icons: IconPaths;
  readonly speed: Speed;
  readonly volume: Volume;
  readonly timeline: Timeline;
  readonly info: Info;
  // the bar's elements, once hydrated
  readonly els = {} as BarElements;

  constructor(icons: IconPaths, parts: ChromeParts) {
    this.icons = icons;
    this.speed = parts.speed;
    this.volume = parts.volume;
    this.timeline = parts.timeline;
    this.info = parts.info;
  }

  // the handlers (Ui's)
  togglePlayback(): void {}
  seekBeat(_beat: number): void {}
  previous(): void {}
  next(): void {}
  home(event: MouseEvent): void {}
  backToPreview(): void {}
  skipIntro(): void {}
  openHiddenSettings(): void {}
  toggleSettings(open?: boolean): void {}
  toggleFullscreen(): void {}
  toggleFollow360(): void {}
  togglePopover(id: PopoverId): void {}
  toggleChip(id: ChipId): void {}
  emitPanels(): void {}
  copyLink(withTime: boolean, withCamera: boolean): void {}
  menuAddToPlaylist(): void {}
  menuOpenInApp(): void {}
  randomReroll(): void {}
  randomCancel(): void {}
  // the countdown's link: true when it played the score
  randomPlayNow(event: MouseEvent): boolean {
    return false;
  }
  toggleOverlay(): void {}
  closeOverlay(): void {}
}
