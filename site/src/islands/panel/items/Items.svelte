<script lang="ts">
  import ColorRow from "./ColorRow.svelte";
  import Group from "./Group.svelte";
  import Header from "./Header.svelte";
  import HighlightRow from "./HighlightRow.svelte";
  import Hint from "./Hint.svelte";
  import { unknownItem, type Item } from "../panel.ts";
  import RangeRow from "./RangeRow.svelte";
  import SelectRow from "./SelectRow.svelte";
  import Special from "./Special.svelte";
  import SwitchRow from "./SwitchRow.svelte";

  interface Props {
    items: Item[];
    tab: string;
  }

  // `tab`: the pane's (its inner tabs' state)
  let { items, tab }: Props = $props();
</script>

{#each items as item}
  {#if "special" in item}
    <Special {item} {tab} />
  {:else if "header" in item}
    <Header {item} {tab} />
  {:else if "hint" in item}
    <Hint {item} />
  {:else if "switch" in item}
    <SwitchRow {item} />
  {:else if "range" in item}
    <RangeRow {item} />
  {:else if "select" in item}
    <SelectRow {item} />
  {:else if "color" in item}
    <ColorRow {item} />
  {:else if "highlight" in item}
    <HighlightRow {item} />
  {:else if "group" in item}
    <Group {item} {tab} />
  {:else}
    {unknownItem(item)}
  {/if}
{/each}
