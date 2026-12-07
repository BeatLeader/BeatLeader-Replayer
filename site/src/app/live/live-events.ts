// The live view's socket events: the channel's state, its recordings and the menu movement.
import type { LiveView, Profile, Intermission } from "./live.ts";
import { showActivity, isCurrent, menuLoad } from "./live-phases.ts";
import { getApiUrl, net } from "../net/net.ts";
import * as shell from "./shell/index.ts";
import type {
  Channel,
  CommandError,
  Json,
  RecordingSummary,
  You,
} from "./shell/index.ts";

export function fetchProfile(view: LiveView) {
  const id = view.playerId;
  fetch(net(`${getApiUrl()}/player/${encodeURIComponent(id)}?stats=false`))
    .then((r) =>
      r.status === 404 ? { missing: true } : r.ok ? r.json() : null,
    )
    .then((p: Profile | null) => {
      if (id !== view.playerId) return;
      view.profile = p;
      if (
        view.card &&
        view.card.kind === "offline" &&
        p &&
        p.missing &&
        view.name === view.playerId
      )
        view.card.kind = "missing";
      view.render();
    })
    .catch(() => {});
}

export function newInter(
  view: LiveView,
  rec: Json = null,
  messages: Uint8Array[] = [],
): Intermission {
  return { rec, gen: view.generation, messages, over: false };
}

export function onState(
  view: LiveView,
  msg: { channel: Channel | null; you: You | null },
  how: { fresh?: boolean } = {},
) {
  view.channel = msg.channel;
  view.you = msg.you;
  view.connection = "joined";
  // a server restart: ids start over; the recording that plays plays to its end
  const load = view.page.load();
  if (how.fresh && load && load.live && load.live.feed && !load.live.feed.ended)
    load.live.feed.finish();
  view.upNext!.set(msg.channel ? msg.channel.upNext : null);
  if (msg.channel && msg.channel.activity === "menu" && !view.inter)
    view.inter = {
      ...newInter(
        view,
        msg.channel.recording ? msg.channel.recording.id : null,
      ),
      joined: true,
    };
  showActivity(view, true);
  view.render();
}

export function onStatus(
  view: LiveView,
  m: { status: string; activity: "map" | "menu" | "offline" },
) {
  if (!view.channel) return;
  view.channel.status = m.status;
  const was = view.channel.activity;
  view.channel.activity = m.activity;
  view.channel.online = m.activity !== "offline";
  if (was !== m.activity) showActivity(view, false);
  view.render();
}

export function onRecording(
  view: LiveView,
  message: { event: string; recording: RecordingSummary },
) {
  if (!view.channel) return;
  view.channel.recording = message.recording;
  if (message.event === "started") {
    view.channel.activity = "map";
    view.channel.map = null;
    if (view.inter) view.inter.over = true;
    view.stats.switches.push({
      at: Math.round(performance.now()),
      event: "started",
      rec: message.recording && message.recording.id,
    });
    showActivity(view, false);
  } else if (message.event === "ended") {
    for (const load of [view.page.load(), view.page.pending()]) {
      if (
        load &&
        load.live &&
        load.live.feed &&
        isCurrent(view, load, message.recording)
      ) {
        // the bytes before `ended` first (the 99 section came right before it)
        pull(view);
        load.live.feed.finish();
        if (load.live.feed.end === null)
          load.live.endType = message.recording.endType || "Unknown";
      }
    }
    view.inter = newInter(
      view,
      message.recording ? message.recording.id : null,
    );
    view.stats.switches.push({
      at: Math.round(performance.now()),
      event: "ended",
      rec: message.recording && message.recording.id,
    });
    view.plan();
  }
  view.render();
}

// PROTOCOL §1.1: ?live= may name an alias or a linked account id; the view and the URL follow the main id
export function onResolved(
  view: LiveView,
  { playerId, requested }: { playerId: string; requested: string },
) {
  view.playerId = playerId;
  view.stats.resolved = { from: requested, to: playerId };
  view.profile = null;
  fetchProfile(view);
  try {
    const search = shell.resolvedSearch(location.search, playerId);
    if (search !== location.search)
      history.replaceState(
        history.state,
        "",
        location.pathname + search + location.hash,
      );
  } catch {}
  view.render();
}

export function onRefused(view: LiveView, e: CommandError) {
  view.stats.refused = e.code + ": " + (e.error || "");
  view.showCard(shell.refusalCard(e.error), String(e.error || ""));
}

export function onMenu(view: LiveView, bytes: Uint8Array) {
  if (!view.inter || view.inter.over) view.inter = newInter(view);
  view.inter.messages.push(bytes);
  for (const load of [view.page.load(), view.page.pending()]) {
    if (
      !load ||
      !load.live ||
      load.live.kind !== "menu" ||
      !load.live.menu ||
      load.live.inter !== view.inter
    )
      continue;
    if (!load.live.menu.push(bytes) && load === view.page.load()) {
      view.inter = newInter(view, null, [bytes]);
      menuLoad(view, { from: "live" });
      return;
    }
  }
  view.plan();
}

export function pull(view: LiveView) {
  const taken = view.socket!.mirror.take();
  if (!taken) return;
  for (const load of [view.page.load(), view.page.pending()]) {
    // the same id after a server restart is another recording (another generation)
    if (
      !load ||
      !load.live ||
      !load.live.feed ||
      load.live.recordingId !== taken.id ||
      load.live.generation !== taken.generation
    )
      continue;
    try {
      load.live.feed.push(taken.bytes, taken.from);
    } catch (e) {
      console.warn("[live] the recording does not read", e);
    }
    return;
  }
}
