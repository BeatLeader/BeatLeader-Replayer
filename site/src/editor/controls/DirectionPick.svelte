<script lang="ts">
  import { DIRECTION_PAD, DIRECTIONS } from "../labels.ts";

  let {
    value,
    onchange,
    label,
  }: { value: number; onchange: (d: number) => void; label?: string } =
    $props();
</script>

<span class="pick-pad" role="group" aria-label={label}>
  {#each DIRECTION_PAD as [d, glyph] (d)}
    <button
      class:on={value === d}
      onclick={() => onchange(d)}
      title={DIRECTIONS[d]}
    >
      {glyph}
    </button>
  {/each}
</span>
