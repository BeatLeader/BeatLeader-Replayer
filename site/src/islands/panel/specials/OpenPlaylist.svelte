<svelte:options runes={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { usePanel } from "../context.ts";

  const panel = usePanel();
  let input: HTMLInputElement;
  let picker: HTMLInputElement;
  let status = $state("");

  function open() {
    status = panel.views.playlists?.open(input.value) ?? "";
  }

  function openFile() {
    const file = picker.files?.[0];
    picker.value = "";
    if (file)
      panel.views.playlists
        ?.openFile(file)
        .catch(
          (e) => (status = `Could not read ${file.name}: ${e.message || e}`),
        );
  }
</script>

<div class="buttonColumn" id="playlistOpenContainer">
  <div class="playlistOpenRow">
    <input
      id="playlistOpenInput"
      class="playlistField"
      type="text"
      placeholder="Playlist id or link"
      title="A BeatLeader playlist: its id, guid or link"
      bind:this={input}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") open();
      }}
    />
    <button
      id="playlistOpenButton"
      class="settingButton"
      title="Open the playlist"
      onclick={open}
    >
      Open
    </button>
  </div>
  <button
    id="playlistFileButton"
    class="settingButton"
    title="Open a .bplist or .bsorlist playlist, or drop it here."
    onclick={() => picker.click()}
  >
    <Icon name="list-ul" /> Open playlist file
  </button>
  <input
    id="playlistFilePicker"
    type="file"
    accept=".bplist,.bsorlist,.json"
    hidden
    bind:this={picker}
    onchange={openFile}
  />
  <p id="playlistOpenStatus" class="hint error">{status}</p>
</div>
