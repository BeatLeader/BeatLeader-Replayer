<script lang="ts">
  import { scriptOwned } from "../markup.ts";
  import { conditionOf } from "../model.ts";
  import type { Hint } from "../panel.ts";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Hint;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  const hidden = $derived(
    item.mod
      ? panel.modHidden([item.mod], item.hidden)
      : panel.hidden(item, conditionOf(item)),
  );
  const className = $derived(["hint", item.class].filter(Boolean).join(" "));
  const state = $derived(panel.hint(item.id));
  const searchHidden = $derived(panel.searchHides(item));
</script>

<!-- One with an id is a page script's (setHint). An empty one stays empty (.hint:empty): a page script fills it. -->
{#if state && typeof item.hint === "string"}
  <p
    id={item.id}
    class={className}
    data-mod={item.mod}
    role={item.role}
    hidden={(state.hidden ?? item.hidden) || searchHidden}
  >
    {state.text ?? item.hint}
  </p>
{:else if item.id && typeof item.hint === "string"}
  <div class="searchItem" hidden={searchHidden}>
    {@html scriptOwned(
      "p",
      {
        id: item.id,
        class: className,
        "data-mod": item.mod,
        role: item.role,
        hidden: item.hidden,
      },
      item.hint,
    )}
  </div>
{:else if typeof item.hint === "string"}
  <p
    class={className}
    data-mod={item.mod}
    role={item.role}
    hidden={hidden || searchHidden}
  >
    {item.hint}
  </p>
{:else}
  <p
    id={item.id}
    class={className}
    data-mod={item.mod}
    role={item.role}
    hidden={hidden || searchHidden}
  >
    {#each item.hint as part}
      {#if typeof part === "string"}
        {part}
      {:else if "b" in part}
        <b>{part.b}</b>
      {:else}
        <button
          type="button"
          class="linkButton inlineLink"
          data-goto={part.goto}
        >
          {part.text}
        </button>
      {/if}
    {/each}
  </p>
{/if}
