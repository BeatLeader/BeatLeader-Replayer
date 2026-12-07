<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { PlaylistPicker } from "./playlist-picker.svelte.ts";

  interface Props {
    picker: PlaylistPicker;
  }

  let { picker }: Props = $props();
</script>

{#if picker.rows && !picker.rows.length}<p class="playlistPickerEmpty">
    No replay playlists you can edit yet.
  </p>{:else if picker.rows}{#each picker.rows as row, i (i)}<button
      type="button"
      class={["playlistPickerRow", row.in && "in"]}
      disabled={picker.busyId === row.id}
      title={row.rowTitle}
      onclick={() => picker.toggle(i)}
    >
      <img src={row.cover} alt="" draggable="false" /><span
        class="playlistPickerText"
      >
        <b>{row.title}</b><small>{row.details}</small>
      </span><Icon name={row.in ? "circle-check" : "circle"} />
    </button>{/each}{/if}
