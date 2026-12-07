import { flushSync, mount, unmount } from "svelte";
import ChatButton from "./chat/ChatButton.svelte";
import ChatMarks from "./chat/ChatMarks.svelte";
import ChatMenu from "./chat/ChatMenu.svelte";
import ChatPanelView from "./chat/ChatPanelView.svelte";
import LiveCard from "./LiveCard.svelte";
import LivePill from "./LivePill.svelte";
import ModDrawer from "./chat/moderation/ModDrawer.svelte";
import UpNextCard from "./UpNextCard.svelte";
import type { ChatPanel } from "./chat/chat-panel.svelte.ts";
import type { LiveUi } from "./live-ui.svelte.ts";

// The live view's UI (a lazy chunk: src/app/live/live.ts imports it), mounted while a live view shows; each function
// returns what removes it.
export { ChatPanel } from "./chat/chat-panel.svelte.ts";
export { LiveUi } from "./live-ui.svelte.ts";

function placed(mounted: ReturnType<typeof mount>): () => void {
  flushSync();
  return () => void unmount(mounted);
}

const removeAll = (removers: (() => void)[]) => () =>
  removers.forEach((remove) => remove());

// The LIVE pill after the bar's time, the channel's card over the page.
export function mountLiveView(ui: LiveUi, goLive: () => void): () => void {
  const time = document.getElementById("songTime");
  const parent = time && time.parentElement;
  const pill = parent
    ? [
        placed(
          mount(LivePill, {
            target: parent,
            anchor: time.nextSibling ?? undefined,
            props: { ui, goLive },
          }),
        ),
      ]
    : [];
  return removeAll([
    ...pill,
    placed(mount(LiveCard, { target: document.body, props: { ui } })),
  ]);
}

export function mountUpNext(ui: LiveUi): () => void {
  return placed(mount(UpNextCard, { target: document.body, props: { ui } }));
}

// The chat panel, its moderation drawer and its menu over the page, its button first in the bar's right end.
export function mountChat(panel: ChatPanel): () => void {
  const right = document.getElementById("barRight");
  const removers = [
    placed(mount(ChatPanelView, { target: document.body, props: { panel } })),
    placed(mount(ModDrawer, { target: document.body, props: { panel } })),
    placed(mount(ChatMenu, { target: document.body, props: { panel } })),
  ];
  if (right)
    removers.push(
      placed(
        mount(ChatButton, {
          target: right,
          anchor: right.firstChild ?? undefined,
          props: { panel },
        }),
      ),
    );
  return removeAll(removers);
}

// The chat's marks on the timeline's track; null without a track.
export function mountChatMarks(panel: ChatPanel): (() => void) | null {
  const track = document.getElementById("timelineTrack");
  return track
    ? placed(mount(ChatMarks, { target: track, props: { panel } }))
    : null;
}
