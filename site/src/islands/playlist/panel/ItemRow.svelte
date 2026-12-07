<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import ItemCover from "./ItemCover.svelte";
  import ItemScore from "./ItemScore.svelte";
  import type { PlaylistPanel } from "./playlist-panel.svelte.ts";
  import type { RowView } from "./types.ts";

  interface Props {
    row: RowView;
    panel: PlaylistPanel;
  }

  let { row, panel }: Props = $props();

  const editing = $derived(panel.editing.noteEditing === row.id);
  const vote = $derived(panel.vote.parts.get(row.id));
  const drop = $derived(
    panel.dropMark?.id === row.id
      ? panel.dropMark.after
        ? "dropAfter"
        : "dropBefore"
      : null,
  );

  function act(
    action: (item: NonNullable<ReturnType<PlaylistPanel["rowItem"]>>) => void,
  ) {
    const item = panel.rowItem(row.id);
    if (item) action(item);
  }

  // An item's note edited in place (Ctrl+Enter saves, Escape cancels).
  function noteField(field: HTMLTextAreaElement) {
    field.value = panel.rowItem(row.id)?.description || "";
    field.focus();
  }

  function noteKey(
    event: KeyboardEvent & { currentTarget: HTMLTextAreaElement },
  ) {
    if (event.key === "Escape") panel.render();
    else if (event.key === "Enter" && (event.ctrlKey || event.metaKey))
      event.currentTarget.form?.requestSubmit();
  }

  function saveNote(event: SubmitEvent & { currentTarget: HTMLFormElement }) {
    event.preventDefault();
    const note = event.currentTarget.querySelector("textarea")?.value ?? "";
    act((item) => panel.editing.saveNote(item, note));
  }
</script>

<div
  class={[
    "playlistItem",
    row.unavailable && "unavailable",
    panel.currentRow === row.id && "current",
    panel.failedRows.has(row.id) && "failed",
    panel.dragging === row.id && "dragging",
    drop,
  ]}
  data-id={row.id}
  draggable={row.editable && !editing ? "true" : "false"}
  title={row.title}
>
  <span class={["playlistItemPosition", row.editable && "draggable"]}>
    <span class="playlistItemNumber">{row.number}</span>{#if row.editable}<Icon
        name="grip-vertical"
      />{/if}
  </span>{#if vote?.pick}<button
      type="button"
      class={[
        "playlistVotePick",
        vote.pick.single && "single",
        vote.pick.on && "on",
        vote.pick.ghost && "ghost",
      ]}
      data-option={vote.id}
      disabled={!vote.pick.enabled}
      title={vote.pick.title}
    >
      {#if vote.pick.on}<Icon name="check" />{/if}
    </button>{/if}<ItemCover url={row.cover} icon={row.coverIcon} />
  <div class="playlistItemInfo">
    <span class="playlistItemSong">{row.song}</span>{#if row.map}<span
        class="playlistItemMap"
      >
        {#each row.map.badges as badge, i (i)}<span
            class={[
              "playlistItemDifficulty",
              badge.empty && "empty",
              badge.current && "current",
            ]}
            style:background-color={badge.color}
            data-entry={badge.entry}
            title={badge.title}
          >
            {badge.text}
          </span>{/each}{#if row.map.stars}<span class="playlistItemStars">
            {row.map.stars}
          </span>{/if}<span class="playlistItemMapper">{row.map.mapper}</span>
      </span>{/if}{#if row.score}<ItemScore
        score={row.score}
      />{:else if row.reason}<span class="playlistItemPlayer">
        {row.reason}
      </span>{/if}{#if row.note && !editing}<span class="playlistItemNote">
        {row.note}
      </span>{/if}{#if vote?.tally}<span
        class="playlistVoteTally"
        title={vote.tally.title}
      >
        <span class="playlistVoteBar">
          <span style:width="{vote.tally.percent}%"></span>
        </span><b>{vote.tally.votes}</b><span>{vote.tally.percent}%</span>
      </span>{/if}{#if editing}<form
        class="playlistNoteForm"
        onsubmit={saveNote}
      >
        <textarea
          class="playlistField"
          maxlength="500"
          rows="3"
          placeholder="A note shown with this replay"
          onkeydown={noteKey}
          {@attach noteField}></textarea><span class="playlistFormButtons">
          <button
            class="playlistIconButton"
            type="submit"
            title="Save (Ctrl+Enter)"
          >
            <Icon name="check" />
          </button><button
            class="playlistIconButton"
            type="button"
            title="Cancel"
            onclick={() => panel.render()}
          >
            <Icon name="xmark" />
          </button>
        </span>
      </form>{/if}
  </div>
  {#if row.editable}<span class="playlistItemActions">
      <button
        class="playlistIconButton"
        type="button"
        title="Edit note"
        onclick={() => act((item) => panel.editing.editNote(item))}
      >
        <Icon name="pen" />
      </button><button
        class="playlistIconButton"
        type="button"
        title="Remove from playlist"
        onclick={() => act((item) => panel.editing.removeItem(item))}
      >
        <Icon name="trash-can" />
      </button>
    </span>{/if}
</div>
