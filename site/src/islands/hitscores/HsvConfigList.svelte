<script lang="ts">
  import { tick } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import type { HitScoreConfigs } from "../../app/hud/hit-score-configs.svelte.ts";

  interface Props {
    configs: HitScoreConfigs;
    icons: IconPaths;
  }

  let { configs, icons }: Props = $props();
  setIcons(() => icons);

  let file = $state<HTMLInputElement>();
  let pasteField = $state<HTMLTextAreaElement>();
  let linkField = $state<HTMLInputElement>();
  let pasted = $state("");
  let link = $state("");

  async function showImport(mode: "paste" | "url") {
    configs.importMode = mode;
    await tick();
    (mode === "paste" ? pasteField : linkField)?.focus();
  }

  async function runImport() {
    const paste = configs.importMode === "paste";
    if (!(await configs.runImport(paste ? pasted : link))) return;
    configs.importMode = null;
    if (paste) pasted = "";
    else link = "";
  }

  async function picked() {
    const f = file?.files?.[0];
    if (file) file.value = "";
    if (f) await configs.importFile(f);
  }
</script>

<div id="hsvList" class="hsvList" role="listbox" aria-label="Hit score configs">
  {#each configs.rows as row (row.id)}
    {@const selected = row.id === configs.selectedId}
    {#snippet pick()}
      <button
        class={["hsvItem", selected && "selected"]}
        role="option"
        aria-selected={selected ? "true" : "false"}
        title={row.note}
        onclick={() => configs.select(row.id)}
      >
        <span class="hsvName">{row.name}</span>{#if row.tag}<span
            class="hsvTag"
          >
            {row.tag}
          </span>{/if}
      </button>
    {/snippet}
    {#if row.local}
      {@const local = row.local}
      <div class="hsvItemRow">
        {@render pick()}
        <button
          class="iconButton hsvItemAction"
          title={`Edit "${local.name}"`}
          aria-label={`Edit "${local.name}"`}
          onclick={() => configs.edit(row.id)}
        >
          <Icon name="pen" />
        </button>
        <button
          class="iconButton hsvItemAction"
          title={`Delete "${local.name}" (Undo follows)`}
          aria-label={`Delete "${local.name}" (Undo follows)`}
          onclick={() => configs.removeLocal(local.id)}
        >
          <Icon name="trash-can" />
        </button>
      </div>
    {:else if row.server}
      {@const server = row.server}
      <div class="hsvItemRow">
        {@render pick()}
        <button
          class="iconButton hsvItemAction"
          title={`Edit "${server.name}"`}
          aria-label={`Edit "${server.name}"`}
          onclick={() => configs.edit(row.id)}
        >
          <Icon name="pen" />
        </button>
        <button
          class="iconButton hsvItemAction"
          title={`Delete "${server.name}" from your BeatLeader configs`}
          aria-label={`Delete "${server.name}" from your BeatLeader configs`}
          onclick={() => configs.serverDelete(server)}
        >
          <Icon name="trash-can" />
        </button>
      </div>
    {:else}
      {@render pick()}
    {/if}
  {/each}
  {#if configs.urlConfig}
    {@const shared = configs.urlConfig}
    <div class="hsvShared">
      Shared on this page: "{shared.name}"
      <button
        class="settingButton"
        onclick={() =>
          configs.addLocal(shared.name, shared.json, { from: shared.id })}
      >
        Import
      </button>
    </div>
  {/if}
</div>
<div class="buttonRow hsvButtons">
  <button
    class="settingButton"
    title="Make a new config from a starting point."
    onclick={() => configs.startCreating()}
  >
    <Icon name="plus" /> New
  </button>
  <button
    class="settingButton"
    title="Import a config file (.json, .hsv, .hsvconfig)."
    onclick={() => file?.click()}
  >
    <Icon name="file-import" /> File
  </button>
  <button
    class="settingButton"
    title="Paste a config's JSON"
    onclick={() => showImport("paste")}
  >
    <Icon name="copy" /> Paste
  </button>
  <button
    class="settingButton"
    title="A config's URL, or a BeatLeader config id / link"
    onclick={() => showImport("url")}
  >
    <Icon name="link" /> URL
  </button>
  <button
    class="settingButton"
    title="Save the selected config as a file."
    onclick={() => configs.exportSelected()}
  >
    <Icon name="file-export" /> Export
  </button>
  <input
    type="file"
    accept=".json,.hsv,.hsvconfig,application/json"
    hidden
    bind:this={file}
    onchange={picked}
  />
</div>
<div class="hsvImport" hidden={configs.importMode === null}>
  <textarea
    rows="6"
    spellcheck="false"
    placeholder={'{ "majorVersion": 3, ... }'}
    hidden={configs.importMode !== "paste"}
    bind:this={pasteField}
    bind:value={pasted}></textarea>
  <input
    type="text"
    spellcheck="false"
    placeholder="https://... or a BeatLeader config id / ?hsvConfig= link"
    hidden={configs.importMode !== "url"}
    bind:this={linkField}
    bind:value={link}
  />
  <div class="buttonRow">
    <button class="settingButton" onclick={runImport}>Import</button>
    <button class="settingButton" onclick={() => (configs.importMode = null)}>
      Cancel
    </button>
  </div>
</div>
