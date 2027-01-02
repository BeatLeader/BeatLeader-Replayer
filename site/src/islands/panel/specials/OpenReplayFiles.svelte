<svelte:options runes={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
</script>

<div class="buttonColumn">
  <button
    id="openFiles"
    class="settingButton"
    title="Open a .bsor replay and its map .zip, or drop them here."
  >
    <Icon name="folder-open" /> Open replay files
  </button>
  <input
    id="file"
    type="file"
    accept=".bsor,.bsortemp,.tarf,.bkmc,.bkacr,.bkaccmp,.bkacf,.zip,.bplist,.bsorlist"
    multiple
    hidden
  />
</div>
