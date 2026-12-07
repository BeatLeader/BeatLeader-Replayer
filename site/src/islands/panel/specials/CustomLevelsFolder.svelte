<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { usePanel } from "../context.ts";

  const panel = usePanel();
  // src/app/library/custom-levels.ts's, once the island is in
  const folder = $derived(
    panel.mounted ? (panel.views.customLevels ?? null) : null,
  );
  const view = $derived(folder?.view);
</script>

<div class="buttonColumn">
  <button
    id="selectCustomLevelsFolder"
    class="settingButton"
    title="Choose your CustomLevels folder so maps load from your disk."
    disabled={view?.selectDisabled}
    onclick={() => folder?.select()}
  >
    <Icon name="folder-open" /> Select CustomLevels folder
  </button>
  <button
    id="clearCustomLevelsFolder"
    class="settingButton"
    title="Forget the chosen folder."
    disabled={view?.clearDisabled}
    onclick={() => folder?.clear()}
  >
    <Icon name="xmark" /> Clear selection
  </button>
  <p
    id="customLevelsFolderStatus"
    class="hint"
    title={view?.title || undefined}
  >
    {view?.status ?? "No CustomLevels folder selected."}
  </p>
</div>
