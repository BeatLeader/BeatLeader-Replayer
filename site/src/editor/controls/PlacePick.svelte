<script lang="ts">
  let {
    x,
    y,
    color = "var(--accent)",
    onchange,
    label,
  }: {
    x: number;
    y: number;
    color?: string;
    onchange: (x: number, y: number) => void;
    label?: string;
  } = $props();
</script>

<span class="pick-grid" role="group" aria-label={label}>
  {#each [2, 1, 0] as row (row)}
    {#each [0, 1, 2, 3] as col (col)}
      <button
        class:on={x === col && y === row}
        style:background={x === col && y === row ? color : null}
        onclick={() => onchange(col, row)}
        title={`Column ${col + 1}, row ${row + 1}`}
        aria-label={`Column ${col + 1}, row ${row + 1}`}
      ></button>
    {/each}
  {/each}
</span>
