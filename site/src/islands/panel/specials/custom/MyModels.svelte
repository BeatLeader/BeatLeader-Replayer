<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type {
    CustomModelsView,
    Kind,
  } from "../../custom-model-views.svelte.ts";
  import ModelIcon from "./ModelIcon.svelte";

  interface Props {
    models: CustomModelsView;
    kind: Kind;
    accept: string;
  }

  let { models, kind, accept }: Props = $props();

  const view = $derived(models.view(kind));
  const info = $derived(models.info(kind));
  const adding = $derived(models.adding[kind]);
  let input = $state<HTMLInputElement>();
  let url = $state("");

  function picked() {
    const chosen = input?.files?.[0];
    if (input) input.value = "";
    if (chosen) models.add(kind, chosen);
  }

  function addUrl() {
    if (!url.trim()) return;
    models.addUrl(kind, url);
    url = "";
  }
</script>

<div class="rsLocal cmMine">
  <div class="rsBar">
    <button
      type="button"
      class="settingButton"
      title="A file from this device; it is kept in this browser."
      onclick={() => input?.click()}
    >
      Add file
    </button>
    <input type="file" {accept} hidden bind:this={input} onchange={picked} />
    <input
      type="url"
      class="rsSearch"
      placeholder="Or a file's URL"
      aria-label="Model URL"
      bind:value={url}
      onkeydown={(e) => e.key === "Enter" && addUrl()}
    />
    <button
      type="button"
      class="settingButton"
      disabled={!url.trim()}
      onclick={addUrl}
    >
      Add
    </button>
  </div>
  {#if adding.line}<p
      class={["hint", adding.error && "error"]}
      role="status"
      id="customModel-{kind}-adding"
    >
      {adding.line}
    </p>{/if}
  <p class="hint">{view.line}</p>
  {#each view.entries as entry (entry.md5)}
    <div class="rsGroup cmEntry" data-entry={entry.md5}>
      <ModelIcon src={entry.icon} video={entry.video} {kind} />
      <div class="rsGroupText">
        <div class="rsGroupName" title={entry.name}>{entry.name}</div>
        <div class="rsGroupSub" title={entry.sub}>
          {entry.uses ? `In use: ${entry.uses}` : entry.sub}
        </div>
        {#if entry.error}<div class="rsGroupSub cmError" title={entry.error}>
            {entry.error}
          </div>{/if}
      </div>
      <span class="rsFileButtons">
        {#each info.buttons as button, index (button.label)}
          <button
            type="button"
            class={["settingButton rsAdd", entry.active[index] && "cmOn"]}
            title={button.title}
            aria-pressed={entry.active[index] ? "true" : "false"}
            onclick={() => models.use(kind, index, entry.source)}
          >
            {button.label}
          </button>
        {/each}
        {#if entry.page}
          <a
            class="iconButton rsIconButton"
            href={entry.page}
            target="_blank"
            rel="noopener noreferrer"
            title="Open on BeatMods"
            aria-label="Open {entry.name} on BeatMods"
          >
            <Icon name="up-right-from-square" />
          </a>
        {/if}
        <button
          type="button"
          class="iconButton rsIconButton"
          title="Remove from My models"
          aria-label="Remove {entry.name}"
          onclick={() => models.remove(kind, entry.md5)}
        >
          <Icon name="trash-can" />
        </button>
      </span>
    </div>
  {/each}
</div>
