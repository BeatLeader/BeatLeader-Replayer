<script lang="ts">
  import { pageModels, type Kind } from "../custom-model-views.svelte.ts";
  import type { Special } from "../panel.ts";
  import { usePanel } from "../context.ts";
  import BrowseModels from "./custom/BrowseModels.svelte";
  import InUse from "./custom/InUse.svelte";
  import MyModels from "./custom/MyModels.svelte";
  import ProfileRow from "./custom/ProfileRow.svelte";

  interface Props {
    item: Extract<Special, { special: "customModel" }>;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  const kind = $derived(item.kind as Kind);
  const models = $derived(panel.mounted ? pageModels.models : undefined);
  let showing = $state<"mine" | "browse">("mine");

  const VIEWS: ["mine" | "browse", string][] = [
    ["mine", "My models"],
    ["browse", "Browse BeatMods"],
  ];
</script>

<div id="customModel-{item.kind}" class="customModel rsRoot">
  {#if models}
    <ProfileRow {models} />
    <InUse {models} {kind} />
    <div class="segmented rsSegmented rsViews" role="tablist">
      {#each VIEWS as [key, name]}
        <button
          type="button"
          role="tab"
          class={showing === key ? "active" : ""}
          aria-selected={showing === key ? "true" : "false"}
          onclick={() => (showing = key)}
        >
          {name}
        </button>
      {/each}
    </div>
    {#if showing === "browse"}
      <BrowseModels {models} {kind} />
    {:else}
      <MyModels {models} {kind} accept={item.accept} />
    {/if}
  {/if}
  <p class="hint">{item.text}</p>
</div>
