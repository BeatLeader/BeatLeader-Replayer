<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { getAllContexts, mount } from "svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import PickerList from "./PickerList.svelte";
  import type { PlaylistPicker } from "./playlist-picker.svelte.ts";

  interface Props {
    picker: PlaylistPicker;
    icons: IconPaths;
  }

  let { picker, icons }: Props = $props();

  setIcons(() => icons);
  const context = getAllContexts();

  // the list the server leaves empty, drawn in the browser only
  function list(target: HTMLElement) {
    mount(PickerList, { target, props: { picker }, context });
  }

  function create(event: SubmitEvent) {
    event.preventDefault();
    picker.create();
  }
</script>

<div id="playlistPickerDialog" role="dialog" aria-label="Add to playlist">
  <div id="playlistPickerHead">
    <b>Add to playlist</b><button
      id="playlistPickerClose"
      class="playlistIconButton"
      title="Close (Esc)"
      onclick={() => picker.close()}
    >
      <Icon name="xmark" />
    </button>
  </div>
  <textarea
    id="playlistPickerNote"
    class="playlistField"
    rows="2"
    maxlength="500"
    placeholder={picker.notePlaceholder}
    bind:this={picker.note}
    oninput={() => picker.noteInput()}
    onblur={() => picker.flushNote()}></textarea>
  <small id="playlistPickerNoteHint">{picker.noteHint}</small>
  <p id="playlistPickerStatus">{picker.status}</p>
  <div id="playlistPickerList" {@attach list}></div>
  <form
    id="playlistPickerCreate"
    class={picker.creating ? "open" : undefined}
    onsubmit={create}
  >
    <input
      id="playlistPickerTitle"
      class="playlistField"
      maxlength="200"
      placeholder="Title"
      value="Favorite replays"
      required
      bind:this={picker.titleInput}
    /><button type="submit" class="playlistButton">Create</button>
  </form>
  <button
    id="playlistPickerNew"
    class="playlistMore"
    onclick={() => picker.newPlaylist()}
  >
    <Icon name="plus" /> New replay playlist
  </button>
</div>
