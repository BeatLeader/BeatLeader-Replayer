<svelte:options runes={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
</script>

<div class="buttonRow">
  <button
    id="exportSettings"
    class="settingButton"
    title="Export settings to a file."
  >
    <Icon name="file-export" /> Export
  </button>
  <button
    id="importSettings"
    class="settingButton"
    title="Import settings from a file."
  >
    <Icon name="file-import" /> Import
  </button>
</div>
<input
  id="importSettingsPicker"
  style="display: none"
  type="file"
  accept=".json"
/>
