<script lang="ts">
  import type { Special } from "../panel.ts";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Extract<Special, { special: "subTabs" }>;
    tab: string;
  }

  let { item, tab }: Props = $props();

  const panel = usePanel();
  const buttons = $state<Record<string, HTMLButtonElement>>({});
</script>

<div class="segmented subTabs" role="tablist" aria-label={item.label}>
  {#each item.tabs as [sub, text]}
    <button
      type="button"
      role="tab"
      data-sub={sub}
      aria-selected={panel.subTab(tab) === sub ? "true" : "false"}
      bind:this={buttons[sub]}
      onclick={() => panel.showSub(tab, sub, true)}
      onkeydown={(event) => panel.subKey(event, tab, buttons)}
    >
      {text}
    </button>
  {/each}
</div>
