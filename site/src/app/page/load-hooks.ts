// The loader's hooks for a page load: what its steps change on the page.
import { promote, keepClock, type PushedSongOf } from "./loads.ts";
import { envOverride, packOf, playerScene, recordedScene } from "../early.ts";
import type { Loader } from "../load/loader.ts";
import type { LoaderHooks } from "../load/loader-types.ts";
import { net } from "../net/net.ts";
import { previewQuery } from "../load/query.ts";
import { levelHash } from "../load/requests.ts";
import type { ScoreData } from "../../islands/chrome/details/info-types.ts";
import { embedCamera } from "./embed.ts";
import { crashed, fail, failPreview } from "./errors.ts";
import { loadEnvironment } from "./environment.ts";
import { mapViewSession, showMapEdit, startLocalWatch } from "./map-view.ts";
import { showStartPage } from "./navigation.ts";
import { syncPassThrough, zenWallsCode } from "./preview.ts";
import {
  bsr,
  currentTime,
  gameSettings,
  held,
  mark,
  page,
  recordedSaber,
  settings,
  vivifyOff,
  type Load,
  type LoadInfo,
  type Session,
} from "./state.ts";

export interface LoadSteps {
  l: Load;
  staged: boolean;
  startTime: number;
  whole: boolean;
  later(fn: () => void): void;
  gone(): boolean;
  maybeStart(): void;
  songPlayable(): void;
  songFailed(error: unknown): void;
  heldSong(
    bytes: Uint8Array | null | undefined | Promise<Uint8Array | null>,
  ): void;
  wholeSong(): void;
}

export function loaderHooks({
  l: load,
  staged,
  startTime,
  whole,
  later,
  gone,
  maybeStart,
  songPlayable,
  songFailed,
  heldSong,
  wholeSong,
}: LoadSteps): LoaderHooks {
  const {
    player,
    song,
    ui,
    info,
    previewUi,
    playlist,
    mapSettings,
    cinema,
    switches,
  } = page;
  // "Player's environment" is known with the replay's head, which a score's map can beat: the pack waits for it
  const waitsForPlayer = () =>
    settings.get("environment") === "player" &&
    !envOverride(settings) &&
    !load.replayInfo &&
    !load.preview &&
    !(load.live && load.live.kind === "menu");
  const chooseEnvironment = (scene: string) => {
    const env =
      envOverride(settings) ||
      packOf(
        playerScene(settings, load.replayInfo?.environment) ||
          load.cinemaScene ||
          scene,
      );
    load.env = env;
    mark("environment");
    if (
      load.stage === "pending" &&
      load.live &&
      load.live.restage &&
      env !== page.loadedEnv
    ) {
      mark("stageEnvMismatch");
      setTimeout(
        () => !gone() && load.stage === "pending" && load.live!.restage!(),
        0,
      );
      return;
    }
    if (!load.keepSong) page.loadBg.environment(env);
    loadEnvironment(env)
      .catch((e) => console.warn("environment", e))
      .then(() => {
        if (gone()) return;
        mark("envLoaded");
        load.envDone = true;
        maybeStart();
      });
  };
  const hooks: LoaderHooks = {
    status: (text) => (load.message = text),
    timing: mark,
    now: staged ? () => currentTime() : null,
    zenWalls: zenWallsCode,
    info: (value: unknown) => {
      const i = value as LoadInfo;
      load.info = i;
      if (i.preview) {
        later(() => {
          info.preview({ name: i.song, mapper: i.mapper, hash: i.hash });
          previewUi.map(i);
          if (load === page.load) showMapEdit(load);
        });
      }
      const replay = i.replay;
      if (replay) {
        load.replayInfo = replay;
        if (load.environmentWaits && load.scene !== undefined) {
          load.environmentWaits = false;
          chooseEnvironment(load.scene);
        }
        later(() => {
          info.replayInfo(replay);
          page.switches.recordedEnvironment(recordedScene(replay.environment));
          playlist.matchMapItem(replay.hash!);
        });
      }
      if (load.mapView && !i.preview) {
        load.mapView.difficulty =
          load.mapView.difficulty || i.difficulty || null;
        load.mapView.mode = load.mapView.mode || i.mode || null;
      }
    },
    recorded: (header) =>
      later(() => {
        page.colors.recordedColors(header.colors);
        page.hitScoresUi.recordedProfile(header.hsv);
        page.switches.recordedEffects(header.effects);
        recordedSaber(header.saber);
      }),
    score: (value: unknown) => {
      const data = value as ScoreData;
      later(() => info.score(data));
      if (
        load.mapView &&
        data &&
        data.song &&
        data.song.hash &&
        !load.mapView.hash
      )
        load.mapView.hash = levelHash(data.song.hash);
    },
    mapSource: (url) => later(() => info.mapSource(url)),
    difficulties: (sets, pick) =>
      later(() => load === page.load && previewUi.difficulties(sets, pick)),
    previewResolved: (s) =>
      later(
        () =>
          load === page.load &&
          s.hash &&
          history.replaceState(
            history.state,
            "",
            location.pathname +
              "?" +
              previewQuery({ hash: s.hash }, s.difficulty, s.mode),
          ),
      ),
    customData: () => load === page.load && load.session && switches.session(),
    environment: (scene) => {
      // the map's settings request before the pack's choice (it may ask for the map's own environment) and the session (Chroma's)
      later(() => load === page.load && mapSettings.load());
      load.scene = scene;
      if (waitsForPlayer()) {
        load.environmentWaits = true;
        mark("environmentWaits");
        return;
      }
      chooseEnvironment(scene);
    },
    unswap: () => {
      if (gone() || !load.swap) return;
      if (load.stage === "pending") promote(load);
      load.swap = false;
      load.keepSong = false;
      load.songReady = false;
      load.songSource = null;
      load.resumeSong = false;
      load.cinemaScene = undefined;
      if (!gameSettings && !page.overlay.enabled) page.loadBg.show(true);
      song.release();
      cinema.reset();
      mapSettings.newLoad();
      mark("unswap");
    },
    song: {
      url: (url, songDuration) => {
        if (load.keepSong) return;
        if (load.stage === "pending") {
          load.songLater = () => hooks.song.url(url, songDuration);
          return;
        }
        load.songSource = { url: net(url) };
        if (held !== null)
          return heldSong(
            fetch(net(url), { signal: load.loader.signal })
              .then((r) => (r.ok ? r.arrayBuffer() : null))
              .then((b) => b && new Uint8Array(b)),
          );
        const go = () =>
          song.load(net(url), {
            duration: songDuration,
            whole,
            copyNow: !!load.mapView && !page.songSpectrum.done,
          });
        (load.live && load.started ? keepClock(go) : go()).then(
          songPlayable,
          songFailed,
        );
      },
      pushed: (songDuration) => {
        if (load.keepSong) return;
        if (load.stage === "pending") return;
        load.songSource = { pushed: true };
        if (held !== null || !song.canStream) return;
        const pushed: PushedSongOf = song.loadPushed(songDuration);
        load.pushed = pushed;
        if (startTime > 0) pushed.want(startTime);
        pushed.playable.then(songPlayable, songFailed);
      },
      push: (bytes) => load.pushed && load.pushed.push(bytes),
      end: () => {
        if (load.pushed) {
          mark("songComplete");
          load.pushed.end();
        }
      },
      restart: () => load.pushed && load.pushed.restart(),
      whole: (bytes) => {
        if (load.keepSong) return;
        if (load.stage === "pending") {
          load.songLater = () => hooks.song.whole(bytes);
          return;
        }
        load.songSource = { bytes: true };
        if (held !== null) return heldSong(bytes);
        const go = () => song.loadBytes(bytes, { whole });
        (load.live && load.started ? keepClock(go) : go()).then(
          songPlayable,
          songFailed,
        );
      },
    },
    ready: (value: unknown) => {
      const session = value as Session;
      if (load.stage === "pending") {
        load.stagedSession = session;
        mark("staged");
        return;
      }
      load.session = session;
      syncPassThrough(load);
      bsr.replay = session;
      ui.loaded();
      const replayInfo = load.replayInfo || {};
      ui.setReplaySpeed(replayInfo, page.speedFromUrl);
      if (page.embeddedTransport.rate !== undefined)
        ui.speedHandler(page.embeddedTransport.rate);
      embedCamera();
      info.session(
        session,
        load.loader.mode || replayInfo.mode || session.characteristic || null,
        load.loader.difficulty ||
          replayInfo.difficulty ||
          session.difficulty ||
          null,
      );
      info.mapCover(player.map_cover());
      if (held !== null) {
        if (load.heldSeconds! > 0) player.set_song_length(load.heldSeconds!);
        if (!load.songSource || load.songSource.pushed)
          load.loader.mapComplete.then(() => {
            if (load === page.load) wholeSong();
          });
      } else if (
        load.songSource &&
        load.songSource.pushed &&
        !load.pushed &&
        !load.songReady
      ) {
        wholeSong();
      } else if (!load.songSource && !load.songReady) {
        load.loader.mapComplete.then(() => {
          if (load === page.load && !load.songSource && !load.songReady)
            wholeSong();
        });
      }
      load.loader.mapComplete.then(
        () => load === page.load && info.mapCover(player.map_cover()),
      );
      load.loader.mapComplete.then(() => {
        if (load === page.load) cinema.open(load);
      });
      // Vivify: other difficulties load nothing of it (not even vivify.ts).
      if (load.swap) {
        if (page.vivify && page.vivify.content && page.vivify.fits(load))
          load.vivifyKept = true;
        else player.vivify_reload();
      }
      load.vivifyMap = player.vivify_request() !== "null";
      page.reesabers.vivifyMap = load.vivifyMap;
      const vivifyMap = load.vivifyMap && !vivifyOff;
      if (load.vivifyKept && !vivifyMap)
        page.vivify!.kept(load, () => load === page.load);
      (vivifyMap
        ? import("../vivify/vivify.ts").then((m) =>
            (page.vivify = page.vivify || new m.Vivify(player, { mark })).open(
              load,
              () => load === page.load,
            ),
          )
        : Promise.resolve()
      )
        .catch((e) => crashed() || console.warn("Vivify", e))
        .finally(() => {
          if (load !== page.load) return;
          load.vivifyDone = true;
          bsr.vivify =
            (vivifyMap || load.vivifyKept) && page.vivify
              ? page.vivify.info
              : null;
          if (vivifyMap) mapSettings.vivify();
          maybeStart();
        });
      if (load.preview && load.mapView) {
        const p =
          load.loader.preview ||
          ({} as Partial<NonNullable<Loader["preview"]>>);
        Object.assign(load.mapView, {
          hash: p.hash || load.mapView.hash || null,
          difficulty: load.loader.difficulty || load.mapView.difficulty,
          mode: load.loader.mode || load.mapView.mode,
        });
      }
      if (load.mapView) {
        page.songSpectrum.setKey(load.mapView.hash);
        mapViewSession();
      }
      if (load.preview && load.previewSource && load.previewSource.local)
        startLocalWatch(load);
      if (load.reloadAt)
        bsr.reloadMs = Math.round(performance.now() - load.reloadAt);
      page.gameView.sessionStarted();
      page.ui.setRotationMode(page.player.is_rotation_mode());
      switches.session();
      mapSettings.load();
      page.hitSounds.refreshTimes(true);
      playlist.loaded();
      maybeStart();
    },
    failed: (message) => {
      if (gone()) return;
      if (load.stage === "pending") {
        promote(load);
        try {
          song.pause();
        } catch {}
      }
      fail(message);
      if (load.preview) {
        failPreview(message, () => {
          history.pushState({}, "", location.pathname);
          showStartPage();
        });
      }
      playlist.onLoadFailed();
      mapSettings.load();
    },
  };
  return hooks;
}
