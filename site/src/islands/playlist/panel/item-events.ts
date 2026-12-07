// #playlistItems' listeners: a row or a difficulty chip plays it, a vote pick toggles; hover prefetches after
// HOVER_PREFETCH_DELAY, a press at once; an editor drags a row before or after another.
import { entryKey, isPlayable } from "../entries.ts";
import type { Entry, Item } from "../library.ts";
import type { PlaylistPanel } from "./playlist-panel.svelte.ts";

const HOVER_PREFETCH_DELAY = 150;
const PREFETCH_TARGETS = "[data-entry], .playlistItem";

type Timer = ReturnType<typeof setTimeout>;

function rowItem(panel: PlaylistPanel, row: Element | null): Item | undefined {
  return row
    ? panel.rowItem(Number((row as HTMLElement).dataset.id))
    : undefined;
}

function click(panel: PlaylistPanel, event: MouseEvent) {
  const target = event.target as Element;
  const pick = target.closest<HTMLElement>(".playlistVotePick");
  if (pick) {
    panel.vote.togglePick(Number(pick.dataset.option));
    return;
  }
  if (target.closest("button, form")) return;
  const item = rowItem(panel, target.closest(".playlistItem"));
  if (!item) return;
  const chip = target.closest<HTMLElement>("[data-entry]");
  if (chip) {
    const entry = (item.entries || []).find(
      (entry) => entryKey(entry) === chip.dataset.entry,
    );
    if (
      isPlayable(entry) &&
      !(
        item.id === panel.currentId && chip.dataset.entry === panel.currentEntry
      )
    )
      panel.playItem(item, entry as Entry);
  } else if (item.id !== panel.currentId && !item.hidden) {
    panel.playFirst(item);
  }
}

function prefetch(panel: PlaylistPanel, target: HTMLElement | null) {
  const item = target && rowItem(panel, target.closest(".playlistItem"));
  if (item) panel.prefetchEntry(item, target.dataset.entry);
}

export function listenItems(
  panel: PlaylistPanel,
  list: HTMLElement,
): () => void {
  let hovered: Element | null = null;
  let hoverTimeout: Timer | undefined;
  let dragged: Item | undefined;
  let dropTarget: { item: Item; after: boolean } | null = null;
  const listeners: [string, (event: never) => void][] = [
    ["click", (event: MouseEvent) => click(panel, event)],
    [
      "mouseover",
      (event: MouseEvent) => {
        const target = (event.target as Element).closest<HTMLElement>(
          PREFETCH_TARGETS,
        );
        if (target === hovered) return;
        hovered = target;
        clearTimeout(hoverTimeout);
        if (target)
          hoverTimeout = setTimeout(
            () => prefetch(panel, target),
            HOVER_PREFETCH_DELAY,
          );
      },
    ],
    [
      "mouseleave",
      () => {
        hovered = null;
        clearTimeout(hoverTimeout);
      },
    ],
    [
      "pointerdown",
      (event: PointerEvent) =>
        prefetch(
          panel,
          (event.target as Element).closest<HTMLElement>(PREFETCH_TARGETS),
        ),
    ],
    [
      "dragstart",
      (event: DragEvent) => {
        dragged = rowItem(
          panel,
          (event.target as Element).closest(".playlistItem"),
        );
        if (!dragged || !event.dataTransfer) return;
        event.dataTransfer.effectAllowed = "move";
        event.dataTransfer.setData("text/plain", String(dragged.id));
        panel.dragging = dragged.id;
      },
    ],
    [
      "dragover",
      (event: DragEvent) => {
        const row =
          dragged && (event.target as Element).closest(".playlistItem");
        const item = rowItem(panel, row || null);
        if (!row || !item) return;
        event.preventDefault();
        const rect = row.getBoundingClientRect();
        const after = event.clientY > rect.top + rect.height / 2;
        panel.dropMark = { id: item.id, after };
        dropTarget = { item, after };
      },
    ],
    [
      "drop",
      (event: DragEvent) => {
        event.preventDefault();
        if (dragged && dropTarget)
          panel.editing.moveItem(dragged, dropTarget.item, dropTarget.after);
      },
    ],
    [
      "dragend",
      () => {
        panel.dropMark = null;
        panel.dragging = null;
        dragged = undefined;
        dropTarget = null;
      },
    ],
  ];
  for (const [type, listener] of listeners)
    list.addEventListener(type, listener as EventListener);
  return () => {
    for (const [type, listener] of listeners)
      list.removeEventListener(type, listener as EventListener);
  };
}
