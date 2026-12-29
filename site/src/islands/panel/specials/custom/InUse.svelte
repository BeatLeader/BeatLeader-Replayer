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
  }

  let { models, kind }: Props = $props();

  const view = $derived(models.view(kind));
</script>

<div class="rsSubhead">In use</div>
{#each view.parts as row (row.part)}
  <div class="row" title={row.title} data-part={row.part}>
    <span class="rowLabel">{row.label}</span>
    <select
      class="settingSelect cmChoice"
      aria-label={row.label}
      onchange={(e) => models.choose(row.part, e.currentTarget.value)}
    >
      {#each row.options as [value, label] (value)}
        <option {value} selected={value === row.choice}>{label}</option>
      {/each}
    </select>
  </div>
  {#if row.line}
    <div
      class="cmLine"
      role="status"
      data-part={row.part}
      data-state={row.state}
      data-error={String(row.error)}
    >
      {#if row.icon}<ModelIcon
          src={row.icon}
          video={row.video}
          {kind}
          class="cmIcon"
        />{/if}<span class={["hint", "cmGrow", row.error && "error"]}>
        {row.line}
      </span>
      {#if row.page}
        <a
          class="iconButton rsIconButton"
          href={row.page}
          target="_blank"
          rel="noopener noreferrer"
          title="Open on BeatMods"
          aria-label="Open {row.name} on BeatMods"
        >
          <Icon name="up-right-from-square" />
        </a>
      {/if}
    </div>
  {/if}
{/each}
