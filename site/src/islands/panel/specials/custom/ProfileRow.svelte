<script lang="ts">
  import type { CustomModelsView } from "../../custom-model-views.svelte.ts";

  interface Props {
    models: CustomModelsView;
  }

  let { models }: Props = $props();

  const profiles = $derived(models.profiles());
  let editing = $state<"" | "new" | "rename" | "delete">("");
  let draft = $state("");
  let error = $state("");

  function start(mode: "new" | "rename" | "delete") {
    editing = mode;
    draft = mode === "rename" ? profiles.current : "";
    error = "";
  }

  function confirm() {
    if (editing === "delete") {
      models.deleteProfile(profiles.current);
      editing = "";
      return;
    }
    const renaming = editing === "rename" ? profiles.current : undefined;
    const checked = models.checkProfile(draft, renaming);
    if (checked.error || !checked.name) {
      error = checked.error ?? "";
      return;
    }
    if (renaming) models.renameProfile(renaming, checked.name);
    else models.saveProfile(checked.name);
    editing = "";
  }
</script>

<div
  class="row"
  title="Saved sets of custom models with their switches and tweaks."
>
  <span class="rowLabel">Profile</span>
  <select
    class="settingSelect"
    aria-label="Profile"
    onchange={(e) => models.applyProfile(e.currentTarget.value)}
  >
    {#each profiles.options as [name, label] (name)}
      <option value={name} selected={name === profiles.current}>{label}</option>
    {/each}
  </select>
</div>
<div class="rsBar cmProfile">
  {#if editing === "delete"}
    <span class="hint cmGrow">Delete {profiles.current}?</span>
    <button type="button" class="settingButton" onclick={confirm}>
      Delete
    </button>
    <button type="button" class="settingButton" onclick={() => (editing = "")}>
      Cancel
    </button>
  {:else if editing}
    <input
      class="rsSearch"
      type="text"
      maxlength="40"
      placeholder="Profile name"
      aria-label="Profile name"
      bind:value={draft}
      onkeydown={(e) => {
        if (e.key === "Enter") confirm();
        if (e.key === "Escape") editing = "";
      }}
    />
    <button type="button" class="settingButton" onclick={confirm}>
      {editing === "rename" ? "Rename" : "Save"}
    </button>
    <button type="button" class="settingButton" onclick={() => (editing = "")}>
      Cancel
    </button>
  {:else}
    <button
      type="button"
      class="settingButton"
      disabled={!profiles.current}
      title="Keep the current choice in this profile"
      onclick={() => models.saveProfile(profiles.current)}
    >
      Save
    </button>
    <button
      type="button"
      class="settingButton"
      title="Keep the current choice as a new profile"
      onclick={() => start("new")}
    >
      Save as…
    </button>
    <button
      type="button"
      class="settingButton"
      disabled={!profiles.current}
      onclick={() => start("rename")}
    >
      Rename…
    </button>
    <button
      type="button"
      class="settingButton"
      disabled={!profiles.current}
      onclick={() => start("delete")}
    >
      Delete
    </button>
  {/if}
</div>
{#if error && editing}<p class="hint error">{error}</p>{/if}
