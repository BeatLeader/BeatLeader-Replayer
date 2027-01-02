// The chrome in the browser: what the bar, the corner, the panels, the menu and the keys do; layout is read only on
// resize and pointer events.
import { flushSync } from "svelte";
import type { IconPaths } from "#lib/icons.ts";
import { setupControls } from "#lib/select-menu.svelte.ts";
import { leaderboardId } from "../../../app/chrome/leaderboard.ts";
import { applyGlass } from "../../../app/chrome/glass.ts";
import { applyMotion, followMotion } from "../../../app/chrome/motion.ts";
import { fillRanges } from "../../../app/chrome/range-fill.ts";
import { IntroSkip, RandomReplay } from "../../../app/chrome/extras.ts";
import { beatsShown, formatBeat } from "../../../app/map-view/map-view.ts";
import { getApiUrl, net } from "../../../app/net/net.ts";
import * as boot from "../../../app/boot-pkg.ts";
import * as engine from "../../../app/pkg/bsr_web.js";
import { LazySettingsPanel } from "../../panel/lazy.ts";
import type { SettingsStore } from "../../panel/panel-types.ts";
import type { ChipId } from "../details/info-types.ts";
import { Info } from "../details/info.svelte.ts";
import { mountChrome } from "../mount.ts";
import { HotkeyHelp } from "../notices/hotkey-help.svelte.ts";
import { HotkeyNotification } from "../notices/notification.svelte.ts";
import { bindPanelControls } from "../playback/panel-controls.svelte.ts";
import { Speed, type ReplaySpeedInfo } from "../playback/speed.svelte.ts";
import { Timeline } from "../playback/timeline.svelte.ts";
import type {
  ChromePlayer,
  ChromeRules,
  ChromeSettings,
  Notify,
  UiActions,
} from "../types.ts";
import { ChromeView, type PopoverId } from "../view.svelte.ts";
import { Volume } from "../playback/volume.svelte.ts";
import { watchActivity } from "./activity.ts";
import { cornerBottomKeeper, timeFitsCentered } from "./bar-layout.ts";
import { listenContextMenu } from "./context-menu.ts";
import { Fullscreen } from "./fullscreen.ts";
import { listenHotkeys } from "./hotkeys.ts";
import { openPanels, shownPanels } from "./panels.ts";
import { listenWheelSeek } from "./wheel-seek.ts";

const CHROME_RULES: ChromeRules = engine;
const UPDATE_MS = 100;
// while frames stream the timeline is rebuilt as they arrive, this often at most
const TIMELINE_REFRESH_MS = 2000;
const NARROW_SCREEN = "(max-width: 520px)";
const ESCAPE_KEY_CODE = 27;
// the popover hosts the chrome draws itself
const OWN_POPOVERS = new Set([
  "speedControl",
  "volumeControl",
  "mapLeaderboard",
]);

export class Ui extends ChromeView {
  readonly player: ChromePlayer;
  readonly settings: ChromeSettings;
  readonly actions: UiActions;
  readonly introSkip: IntroSkip;
  readonly random: RandomReplay;
  readonly notification: HotkeyNotification;
  readonly help: HotkeyHelp;
  readonly settingsPanel: LazySettingsPanel;
  readonly notify: Notify;
  // the context menu's "Add to playlist" (src/islands/playlist/lazy.ts)
  playlistMenu: { available(): boolean; open(): void } | null = null;
  // the map view's steps take the wheel over the scene first (true: taken)
  sceneWheel: ((event: WheelEvent) => boolean) | null = null;
  // the overlay's collapsed mode keeps the bar shown
  keepShown = false;
  // the overlay expands its mini view first; the function it returns undoes that when the browser refuses
  beforeFullscreen: (() => (() => void) | null) | null = null;

  readonly #fullscreen: Fullscreen;
  #duration = 0;
  #lastUpdate = 0;
  #timelineData: engine.TimelineGraphData | null = null;
  #timelineKey: string | null = null;
  #timelineCheckedAt = 0;
  #userActive = true;
  #controlsHidden = false;
  #shown: boolean | undefined;
  #detailsMini = false;
  #narrowScreen: MediaQueryList | null = null;
  #panelListeners: (() => void)[] = [];

  constructor(
    player: ChromePlayer,
    settings: ChromeSettings & SettingsStore,
    actions: UiActions,
    icons: IconPaths,
  ) {
    // the timeline's actions reach this chrome once it is made
    let ui!: Ui;
    const timelineActions = {
      loaded: () => actions.loaded(),
      duration: () => actions.duration(),
      currentTime: () => actions.currentTime(),
      seek: (t: number) => ui.seek(t),
      hold: (pressed: boolean) => actions.holdForScrub(pressed),
      speed: () => ui.speed.base,
      beats: () => ui.showsBeats(),
      timeToBeat: (t: number) => player.time_to_beat(t),
    };
    super(icons, {
      speed: new Speed(
        settings,
        {
          setSpeed: (rate) => actions.setSpeed(rate),
          currentTime: () => actions.currentTime(),
        },
        new engine.SpeedState(),
      ),
      volume: new Volume(settings, (volume) => actions.setVolume(volume), boot),
      timeline: new Timeline(settings, timelineActions, CHROME_RULES),
      info: new Info({ net, apiUrl: getApiUrl, leaderboardId }, CHROME_RULES),
    });
    ui = this;
    this.player = player;
    this.settings = settings;
    this.actions = actions;
    this.notification = new HotkeyNotification(() => this.emitPanels());
    // a note goes at the first tap or click anywhere
    document.addEventListener(
      "pointerdown",
      () => this.notification.noted && this.notification.hide(),
      true,
    );
    this.notify = (text, icon, link, note) =>
      this.notification.show(text, icon, link, note);
    this.help = new HotkeyHelp(
      () => this.notify("Help Guide", "keyboard"),
      () => this.emitPanels(),
    );
    this.introSkip = new IntroSkip(
      player,
      settings,
      {
        seek: (t) => actions.seek(t),
        currentTime: () => actions.currentTime(),
        playing: () => actions.playing(),
        duration: () => actions.duration(),
      },
      this.notify,
      this.introView,
    );
    this.random = new RandomReplay(
      settings,
      {
        openScore: (id, countWatch) => actions.openScore(id, countWatch),
        loaded: () => actions.randomLoaded(),
        currentTime: () => actions.currentTime(),
        duration: () => actions.duration(),
        playlistActive: () => actions.playlistActive(),
      },
      this.randomView,
    );
    const panelHost = document.querySelector(
      "#settingsContainer .tab-container",
    )!;
    this.settingsPanel = new LazySettingsPanel(panelHost, settings, icons);

    mountChrome(this);
    bindPanelControls(panelHost, settings, this.speed, this.volume, {
      openFiles: (files) => actions.openFiles(files),
      openInApp: () => actions.openInApp(),
      modeChanged: () => this.emitPanels(),
    });
    this.#listenPanels();
    this.#placeDetailsOnResize();
    this.#placeTimeOnResize();
    this.#fullscreen = new Fullscreen({
      changed: (on) => (this.fullscreen = on),
      pageChanged: () => this.updateShowControls(),
      homeScreenHint: () =>
        this.notify(
          "Controls hide until you tap",
          "expand",
          null,
          "Safari on iPhone can’t go fullscreen: for the whole screen, Share → Add to Home Screen.",
        ),
      beforeEnter: () =>
        this.beforeFullscreen ? this.beforeFullscreen() : null,
    });
    listenContextMenu(this);
    listenHotkeys(this);
    listenWheelSeek(this);
    watchActivity({
      areas: [
        this.els.controls,
        document.getElementById("playlistPanel")!,
        document.getElementById("settingsContainer")!,
        this.els.details,
      ],
      panelOpen: () => this.openPanels().length > 0,
      noteShown: () => this.notification.showing && this.notification.noted,
      setActive: (active) => this.#setActive(active),
    });
    // the markup's ranges; later changes fill themselves
    fillRanges();
    followMotion(() => settings.get("uiAnimations"));
    settings.onChange(
      (_, key) =>
        (key === null || key === "uiAnimations") &&
        applyMotion(settings.get("uiAnimations")),
    );
    applyGlass(settings.get("uiGlass"));
    settings.onChange(
      (_, key) =>
        (key === null || key === "uiGlass") &&
        applyGlass(settings.get("uiGlass")),
    );
    settings.onChange((_, key) => {
      if (
        key === null ||
        /^(autoSpeedControls|speedSlow|offsetSlow|slowOn)/.test(key)
      )
        this.speed.computeMissWindows(this.#timelineData);
      if (key === null || /Markers$/.test(key)) this.timeline.drawMarkers();
    });
    this.speed.set(this.speed.base);
  }

  override previous(): void {
    this.actions.previous();
  }

  override next(): void {
    this.actions.next();
  }

  override home(event: MouseEvent): void {
    this.actions.home(event);
  }

  override backToPreview(): void {
    this.actions.backToPreview();
  }

  override skipIntro(): void {
    this.introSkip.skip();
  }

  override randomReroll(): void {
    this.random.reroll();
  }

  override randomCancel(): void {
    this.random.cancel();
  }

  // a plain left click plays it now; a modified one opens the link's own way
  override randomPlayNow(event: MouseEvent): boolean {
    if (
      event.button !== 0 ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.altKey
    )
      return false;
    return this.random.playNow();
  }

  override toggleOverlay(): void {
    this.overlay?.toggleCollapsed();
  }

  override closeOverlay(): void {
    this.overlay?.closeRequest();
  }

  // The bar's pill, so a forgotten object switch is seen whenever the bar shows. `all`: every kind is hidden.
  setHiddenObjects(names: string[], zen: boolean, all = false): void {
    this.hiddenNames = [...names];
    this.hiddenZen = !!zen;
    this.hiddenAll = all;
    this.timeline.previewDisabled = !!zen || all || names.includes("notes");
    if (this.timeline.previewDisabled) {
      this.timeline.previewTarget?.clearTimelinePreview();
    }
  }

  override openHiddenSettings(): void {
    const names = this.hiddenNames;
    this.openSettings(
      this.hiddenZen && !names.length ? "mapview" : "player",
    ).then(
      () =>
        names.length &&
        document
          .getElementById("objectsSection")
          ?.scrollIntoView({ block: "start" }),
    );
  }

  loaded(): void {
    this.challengeLoaded = true;
    const p = this.player;
    this.timeline.setPreviewTarget(
      p.set_timeline_preview && p.clear_timeline_preview
        ? {
            setTimelinePreview: (time, x, y, w, h, lane, resolution) =>
              p.set_timeline_preview!(
                time,
                x,
                y,
                w,
                h,
                lane.animated,
                lane.speed,
                lane.perSecond,
                resolution,
              ),
            clearTimelinePreview: () => p.clear_timeline_preview!(),
          }
        : null,
    );
    this.emitPanels();
  }

  reset(): void {
    this.timeline.reset();
    this.#timelineData = null;
    this.#timelineKey = null;
    this.#timelineCheckedAt = 0;
    this.speed.reset();
    this.progress = engine.format_seconds(0, false);
    this.total = "-:--";
    this.beat = "";
    this.setRotationMode(false);
  }

  setRotationMode(on: boolean): void {
    this.rotationMode = on;
    this.follow360 = on;
    this.player.set_follow_360?.(on);
  }

  override toggleFollow360(): void {
    if (!this.rotationMode) return;
    if (this.camera?.view.active) {
      this.camera.mode(false);
      this.follow360 = true;
    } else {
      this.follow360 = !this.follow360;
    }
    this.player.set_follow_360?.(this.follow360);
    this.notify(
      this.follow360 ? "360° Follow Camera" : "Free Camera",
      this.follow360 ? "rotate-right" : "video",
    );
  }

  // Without ?speed: the replay's own speed (info.speed, else its SS / FS / SF modifier's, marked among the presets).
  setReplaySpeed(info: ReplaySpeedInfo, fromUrl: boolean): void {
    this.speed.setReplaySpeed(info, fromUrl);
  }

  speedHandler(value: number | string): void {
    this.speed.set(value);
  }

  get baseSpeed(): number {
    return this.speed.base;
  }

  override togglePlayback(): void {
    if (this.actions.finished()) this.actions.restart();
    else this.actions.togglePlay();
  }

  seek(time: number): void {
    this.actions.seek(time);
    this.timeline.setProgress(time, this.actions.duration());
  }

  override seekBeat(beat: number): void {
    if (!this.actions.loaded() || !Number.isFinite(beat)) return;
    this.seek(Math.max(0, this.player.beat_to_time(Math.max(0, beat))));
  }

  #refreshTimeline(now: number) {
    if (!this.actions.loaded() || !(this.#duration > 0)) return;
    if (
      this.#timelineCheckedAt &&
      now - this.#timelineCheckedAt < TIMELINE_REFRESH_MS
    )
      return;
    this.#timelineCheckedAt = now;
    const status = JSON.parse(this.player.replay_status());
    const key = `${status.framesReceived}|${this.#duration}`;
    if (key === this.#timelineKey) return;
    this.#timelineKey = key;
    const data = engine.TimelineGraphData.parse(this.player.timeline());
    if (!data) return;
    this.#timelineData = data;
    this.timeline.setData(data);
    this.speed.computeMissWindows(data);
  }

  openPanels(): Element[] {
    return openPanels(this.menuOpen ? this.els.menu : null);
  }

  shownPanels(): HTMLElement[] {
    return shownPanels(this.els.menu);
  }

  // listeners of the panels' open state
  onPanels(listener: () => void): void {
    this.#panelListeners.push(listener);
  }

  override emitPanels(): void {
    this.#panelListeners.forEach((listener) => listener());
  }

  #setSettingsOpen(on: boolean) {
    this.settingsOpen = on;
    document
      .getElementById("settingsContainer")!
      .classList.toggle("settingsActive", on);
  }

  // `except`: the panel staying open (an id, or 'settings')
  closePanels(except?: string): void {
    if (except !== "settings") this.#setSettingsOpen(false);
    if (this.popover && this.popover !== except) this.popover = null;
    if (this.openChip && this.openChip !== except) this.openChip = null;
    // the map view's own popovers
    document
      .querySelectorAll(".popoverHost.open")
      .forEach(
        (host) =>
          host.id !== except &&
          !OWN_POPOVERS.has(host.id) &&
          host.classList.remove("open"),
      );
    if (this.leaderboard && except !== "mapLeaderboard")
      this.leaderboard.toggle(false);
    this.emitPanels();
  }

  override togglePopover(id: PopoverId): void {
    const on = this.popover !== id;
    this.closePanels(id);
    this.popover = on ? id : null;
    this.emitPanels();
  }

  // a tap on a chip on touch: its card toggles
  override toggleChip(id: ChipId): void {
    const on = this.openChip !== id;
    this.closePanels(id);
    this.openChip = on ? id : null;
    this.emitPanels();
  }

  // The panel opens once its island is in (loaded at the first opening).
  override toggleSettings(open?: boolean): void {
    if (!this.settingsPanel.page) {
      this.settingsPanel.load().then(() => this.toggleSettings(open));
      return;
    }
    const on = open === undefined ? !this.settingsOpen : open;
    this.closePanels("settings");
    this.#setSettingsOpen(on);
    if (on) this.settingsPanel.opened();
    this.emitPanels();
  }

  // Resolves once the panel shows `tab`.
  openSettings(tab: string): Promise<void> {
    return this.settingsPanel.load().then(() => {
      this.toggleSettings(true);
      this.showTab(tab);
    });
  }

  showTab(name: string): void {
    this.settingsPanel.showTab(name);
  }

  setCinemaMap(on: boolean): void {
    this.settingsPanel.showLoadTab("cinema", on);
  }

  // the played difficulty requires or suggests Chroma
  setChromaMap(on: boolean): void {
    this.settingsPanel.showLoadTab("chroma", on);
  }

  setMapViewTab(on: boolean): void {
    this.settingsPanel.showLoadTab("mapview", on);
  }

  setAppLinks(on: boolean): void {
    this.appLinks = on;
  }

  showBackToPreview(on: boolean): void {
    this.backToPreviewShown = on;
  }

  #listenPanels() {
    // a click elsewhere closes the open panels
    document.addEventListener("click", (event) => {
      const target = event.target as Element;
      if (this.menuOpen && !target.closest("#ctxMenu")) {
        this.menuOpen = false;
        this.emitPanels();
      }
      // the path at dispatch: a click whose target its own handler re-rendered away is still inside its panel
      if (
        event
          .composedPath()
          .some(
            (node) =>
              node instanceof Element &&
              node.matches(
                "#settingsContainer, #settingsButton, .popoverHost, .chip",
              ),
          )
      )
        return;
      if (this.#anyPanelOpen()) this.closePanels();
    });
    document.addEventListener("keydown", (event) => {
      if (event.keyCode === ESCAPE_KEY_CODE && this.#anyPanelOpen())
        this.closePanels();
    });
    document
      .getElementById("settingsClose")!
      .addEventListener("click", () => this.toggleSettings(false));
    setupControls();
  }

  #anyPanelOpen(): boolean {
    return (
      this.settingsOpen ||
      !!this.popover ||
      !!this.openChip ||
      !!document.querySelector(".popoverHost.open, .chip.open")
    );
  }

  // On a narrow screen the song and player chips sit in the top left corner beside Home and free the bar.
  #placeDetailsOnResize() {
    const keepCornerBottom = cornerBottomKeeper(this.els.corner);
    this.#narrowScreen =
      typeof window.matchMedia === "function"
        ? window.matchMedia(NARROW_SCREEN)
        : null;
    this.#narrowScreen?.addEventListener("change", () => this.placeDetails());
    this.placeDetails();
    keepCornerBottom();
  }

  // `mini`: whether the overlay's mini view shows; its chips are always in the bar (the corner would sit over the host's
  // page, outside the player's regions). Without it the last state stays.
  placeDetails(mini?: boolean): void {
    if (typeof mini === "boolean") this.#detailsMini = mini;
    const inBar =
      this.#detailsMini || !(this.#narrowScreen && this.#narrowScreen.matches);
    if (inBar === this.chipsInBar) return;
    this.chipsInBar = inBar;
    flushSync();
    this.emitPanels();
  }

  #placeTimeOnResize() {
    const place = () => this.placeTime();
    if (typeof ResizeObserver === "function") {
      const observer = new ResizeObserver(place);
      [this.els.barRow, this.els.barMid, this.els.barRight].forEach((el) =>
        observer.observe(el),
      );
    }
    window.addEventListener("resize", place);
    this.settings.onChange(
      (_, key) => (key === null || key === "barCenterTime") && place(),
    );
    place();
  }

  placeTime(): void {
    const centered = timeFitsCentered(
      this.els,
      !!this.settings.get("barCenterTime"),
    );
    if (centered === this.timeCentered) return;
    this.timeCentered = centered;
    this.emitPanels();
  }

  // A map preview, or a replay opened in the map view.
  setMapView(on: boolean): void {
    this.mapView = !!on;
    // the map view's chips and tools come and go: place the time once they are laid out
    requestAnimationFrame(() => this.placeTime());
  }

  showsBeats(): boolean {
    return beatsShown(this.settings.get("beatTime"), this.mapView);
  }

  inFullscreen(): boolean {
    return this.#fullscreen.on;
  }

  setPageFullscreen(on: boolean): void {
    this.#fullscreen.setPageFullscreen(on);
  }

  exitFullscreen(): void {
    this.#fullscreen.exit();
  }

  override toggleFullscreen(): void {
    this.#fullscreen.toggle();
  }

  onFullscreenChange(listener: (on: boolean) => void): void {
    this.#fullscreen.onChange(listener);
  }

  override copyLink(withTime: boolean, withCamera: boolean): void {
    this.#closeMenu();
    const text = this.actions.copyUrl(withTime, withCamera);
    if (navigator.clipboard)
      navigator.clipboard.writeText(text).catch(() => {});
    this.notify("Link copied", "link");
  }

  override menuOpenInApp(): void {
    this.#closeMenu();
    this.actions.openInApp();
  }

  // the menu gives way to the "Add to playlist" dialog
  override menuAddToPlaylist(): void {
    this.#closeMenu();
    this.playlistMenu?.open();
  }

  #closeMenu() {
    this.menuOpen = false;
    this.emitPanels();
  }

  // the H key; returns whether the controls are hidden now
  toggleControlsHidden(): boolean {
    this.#controlsHidden = !this.#controlsHidden;
    return this.#controlsHidden;
  }

  #setActive(active: boolean) {
    if (active === this.#userActive) return;
    this.#userActive = active;
    this.updateShowControls();
  }

  // The page's own fullscreen hides the controls while idle, paused too.
  updateShowControls(): void {
    const show =
      this.keepShown ||
      !!this.clip?.open ||
      !!this.inspect?.open ||
      (this.#controlsHidden
        ? false
        : this.#userActive ||
          (!this.actions.playing() && !this.#fullscreen.page));
    // a note never stays over the scene without the controls
    if (!show && this.notification.noted) this.notification.hide();
    if (show !== this.#shown) {
      this.#shown = show;
      document.body.classList.toggle("showControls", show);
      this.emitPanels();
    }
  }

  // Per frame; the state changes every UPDATE_MS. `buffered`: the playable prefix while files stream.
  update(
    t: number,
    {
      duration,
      playing,
      waiting = false,
      buffered,
    }: {
      duration: number;
      playing: boolean;
      waiting?: boolean;
      buffered: { fraction: number; title: string } | null;
    },
  ): void {
    const now = performance.now();
    this.#duration = duration || 0;
    if (waiting !== this.waiting) this.waiting = waiting;
    if (playing !== this.playing) {
      this.playing = playing;
      this.updateShowControls();
    }
    if (now - this.#lastUpdate < UPDATE_MS) return;
    this.#lastUpdate = now;
    this.progress = engine.format_seconds(t, false);
    this.total = engine.format_duration(this.#duration);
    this.beat =
      this.actions.loaded() && this.showsBeats()
        ? formatBeat(this.player.time_to_beat(t))
        : "";
    this.timeline.setProgress(t, this.#duration);
    this.timeline.setBuffered(
      buffered ? buffered.fraction : null,
      buffered ? buffered.title : "",
    );
    this.#refreshTimeline(now);
    if (this.actions.loaded()) this.speed.update(t);
  }
}
