// The live view's phases: a recording's map or the menu between maps, loaded or staged beside the one that plays.
import {
  type LiveView,
  phaseOf,
  type Load,
  type MapLive,
  type MenuLive,
} from "./live.ts";
import { pull, newInter } from "./live-events.ts";
import * as shell from "./shell/index.ts";
import {
  LiveFeed,
  MenuFeed,
  MENU_DIFFICULTY_FILE,
  type Json,
  type RecordingSummary,
} from "./shell/index.ts";

export function showActivity(view: LiveView, joined: boolean) {
  const channel = view.channel;
  if (!channel) return;
  const load = view.page.load();
  const live = load && load.live;
  const recording = channel.recording;
  const { hideCard, action } = shell.showActivity({
    activity: channel.activity ?? null,
    recordingOpen: !!(recording && !recording.finished),
    recordingPlays: !!(
      live &&
      live.kind === "map" &&
      isCurrent(view, load, recording)
    ),
    recordingEnded: !!(
      live &&
      recording &&
      recording.id === live.recordingId &&
      recording.finished
    ),
    loaded: !!load,
    playing: phaseOf(load),
    joined,
    following: view.following,
    sceneComing: !!(
      view.upNext!.next &&
      !view.upNext!.next.scene &&
      !view.joinWait
    ),
    missing: !!(
      view.profile &&
      view.profile.missing &&
      view.name === view.playerId
    ),
  });
  if (action === "finishThenPlan") live!.feed!.finish();
  if (hideCard) view.hideCard();
  if (action === "plan" || action === "finishThenPlan") view.plan();
  else if (action === "render") view.render();
  else if (action === "loadMap") mapLoad(view, recording!, { from: "live" });
  else if (action === "loadMenu") menuLoad(view, { from: "live" });
  else if (action === "waitForScene") {
    view.joinWait = setTimeout(() => {
      view.joinWait = null;
      if (!view.page.load()) menuLoad(view, { from: "live" });
    }, shell.JOIN_ENV_WAIT_MS);
  } else if (action.startsWith("card:")) view.showCard(action.slice(5));
}

export function menuScene(view: LiveView): string {
  const next = view.upNext!.next;
  return shell.menuScene(next && next.scene, view.lastScene);
}

export function packOfRecording(
  view: LiveView,
  summary: RecordingSummary,
): string | null {
  const next = view.upNext!.forRecording(summary);
  const load = view.page.load();
  const same = !!(
    load &&
    load.live &&
    load.live.kind === "map" &&
    load.live.summary &&
    shell.sameRecordingMap(load.live.summary, summary)
  );
  return shell.packOfRecording(next && next.pack, same, view.page.loadedEnv());
}

export function menuAfter(view: LiveView, load: Load): boolean {
  const i = view.inter;
  return shell.menuAfter(
    i && { rec: i.rec, messages: i.messages.length, over: i.over },
    load.live!.recordingId,
  );
}

export function newer(
  view: LiveView,
  load: Load | null,
): RecordingSummary | null {
  const r = view.channel && view.channel.recording;
  return r && shell.isNewer(r, isCurrent(view, load, r)) ? r : null;
}

export function phaseEnded(view: LiveView, load = view.page.load()): boolean {
  const over = !!(
    view.inter &&
    view.inter.over &&
    load &&
    load.live &&
    load.live.inter === view.inter
  );
  return shell.phaseEnded(
    phaseOf(load),
    view.following,
    over,
    view.page.currentTime(),
  );
}

export function mapLoad(
  view: LiveView,
  summary: RecordingSummary,
  {
    stage = false,
    from = "first",
  }: { stage?: boolean; from?: "first" | "live" } = {},
): Load | null {
  if (view.stopped) return null;
  const prev = view.page.load();
  const same = !!(
    prev &&
    prev.live &&
    prev.live.kind === "map" &&
    prev.session &&
    prev.live.summary &&
    shell.sameRecordingMap(prev.live.summary, summary)
  );
  const keepCanvas = !stage && !!(prev && prev.session && prev.live);
  if (!stage) {
    view.following = true;
    view.userPaused = false;
    view.holding = false;
  }
  view.stats.loads++;
  view.stats.maps++;
  if (same) view.stats.swaps++;
  if (stage) view.stats.staged++;
  else if (keepCanvas) view.stats.unstagedLoads++;
  const map = view.channel && view.channel.map;
  const next = view.upNext!.forRecording(summary);
  const folder = next && next.folder ? next.folder : undefined;
  const generation = view.generation;
  const live = (load: Load): MapLive => {
    const staged = load.stage === "pending";
    return {
      kind: "map",
      recordingId: summary.id,
      generation,
      summary,
      feed: new LiveFeed(
        load,
        summary.id,
        shell.mapReady(staged, from === "first", view.delay),
      ),
      from: staged ? "first" : from,
      startAt: () => view.startAt(load),
      due: () => phaseEnded(view),
      restage: () => restage(view, load, summary),
    };
  };
  const phase = view.page.newLoad(
    (loader) => loader.loadLive(summary, map, folder),
    { swap: same, stage: stage && same, liveStage: stage, keepCanvas, live },
  );
  view.stats.switches.push({
    at: Math.round(performance.now()),
    event: phase.stage === "pending" ? "stageMap" : "loadMap",
    rec: summary.id,
    keepCanvas: !!phase.keepCanvas,
    same,
  });
  view.socket!.mirror.rewind();
  pull(view);
  view.render();
  return phase;
}

export function restage(view: LiveView, load: Load, summary: { id: Json }) {
  if (view.page.pending() !== load) return;
  view.stats.restaged++;
  view.unstaged = summary.id;
  view.page.dropPending();
  view.render();
}

export function menuLoad(
  view: LiveView,
  {
    stage = false,
    from = "first",
  }: { stage?: boolean; from?: "first" | "live" } = {},
): Load | null {
  if (view.stopped) return null;
  const prev = view.page.load();
  const scene = menuScene(view);
  const keepCanvas = !stage && !!(prev && prev.session && prev.live);
  if (!stage) {
    view.following = true;
    view.userPaused = false;
    view.holding = false;
  }
  view.stats.loads++;
  view.stats.menus++;
  if (stage) view.stats.staged++;
  else if (keepCanvas) view.stats.unstagedLoads++;
  if (!view.inter) view.inter = newInter(view);
  const inter = view.inter;
  const menu = shell.menuMap(scene, { id: view.playerId, name: view.name });
  const live = (load: Load): MenuLive => ({
    kind: "menu",
    menu: new MenuFeed(load),
    inter,
    scene,
    from: load.stage === "pending" ? "first" : from,
    startAt: () => view.startAt(load),
    due: () => phaseEnded(view),
    restage: () => restage(view, load, { id: "menu" }),
  });
  const phase = view.page.newLoad(
    (loader) =>
      loader.loadMenu({
        info: menu.info,
        difficulty: menu.difficulty,
        difficultyName: MENU_DIFFICULTY_FILE,
        infoBytes: menu.infoBytes,
      }),
    { liveStage: stage, keepCanvas, live },
  );
  view.stats.switches.push({
    at: Math.round(performance.now()),
    event: phase.stage === "pending" ? "stageMenu" : "loadMenu",
    scene,
    keepCanvas: !!phase.keepCanvas,
  });
  for (const bytes of inter.messages) phase.live!.menu!.push(bytes);
  view.render();
  return phase;
}

export function isCurrent(
  view: LiveView,
  load: Load | null | undefined,
  summary: RecordingSummary | null | undefined,
): boolean {
  return (
    !!(load && load.live && summary) &&
    shell.isCurrent(load.live, summary, view.generation)
  );
}

export function nextPhase(view: LiveView, load: Load) {
  const channel = view.channel;
  if (!channel) return;
  const newerRecording = newer(view, load);
  const next = shell.nextPhase(
    load.live!.kind === "menu",
    menuAfter(view, load),
    !!newerRecording,
    channel.activity === "offline",
    performance.now() - (view.endedAt || 0),
  );
  if (next === "menu") menuLoad(view);
  else if (next === "map") mapLoad(view, newerRecording!);
  else if (next.startsWith("card:")) view.showCard(next.slice(5));
}
