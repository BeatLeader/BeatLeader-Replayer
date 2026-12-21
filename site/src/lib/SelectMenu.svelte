<script lang="ts">
  import type { SelectMenu } from "./select-menu.svelte.ts";

  interface Props {
    menu: SelectMenu;
  }

  let { menu }: Props = $props();
</script>

<!-- The select keeps the focus and its keys move the list (aria-activedescendant): the list and its options take none. -->
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div
  id="selectMenu"
  class="selectMenu"
  role="listbox"
  aria-label={menu.label || undefined}
  style:position={menu.fixed ? "fixed" : "absolute"}
  bind:this={menu.list}
  onmousedown={(e) => e.preventDefault()}
>
  {#each menu.rows as row}
    {#if "group" in row}
      <div class="selectGroup">{row.group}</div>
    {:else}
      <!-- svelte-ignore a11y_click_events_have_key_events a11y_interactive_supports_focus -->
      <div
        id="selectMenuOption{row.index}"
        class={[
          "selectOption",
          row.inGroup && "inGroup",
          row.disabled && "disabled",
          row.selected && "selected",
          row.index === menu.active && "active",
        ]}
        role="option"
        aria-selected={row.selected ? "true" : "false"}
        aria-disabled={row.disabled ? "true" : undefined}
        title={row.title || undefined}
        bind:this={menu.optionElements[row.index]}
        onpointermove={() => menu.setActive(row.index, false)}
        onclick={() => menu.choose(row.index, true)}
      >
        {row.text}
      </div>
    {/if}
  {/each}
</div>
