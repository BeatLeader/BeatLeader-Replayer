<script lang="ts">
  import type { Special } from "../panel.ts";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Extract<Special, { special: "profileColors" }>;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  // src/app/settings/colors.ts's, once the island is in
  const colors = $derived(panel.mounted ? (panel.views.colors ?? null) : null);
</script>

<div class="schemeGrid profileGrid">
  {#each item.cells as cell}
    {@const i = colors ? colors.view.keys.indexOf(cell.key) : -1}
    {@const color = colors ? colors.view.profile[i] : undefined}
    <label
      class={["schemeColor profileColor", color === null && "unset"]}
      title={cell.title}
    >
      <input
        type="color"
        id={cell.key}
        value={colors ? color || colors.view.unset[i] : cell.value}
        oninput={(event) => colors?.setProfile(i, event.currentTarget.value)}
      />
      <span>{cell.label}</span>
      <button
        type="button"
        class="clearColor"
        data-clear={cell.key}
        title="Not set"
        onclick={() => colors?.setProfile(i, null)}
      >
        &times;
      </button>
    </label>
  {/each}
</div>
