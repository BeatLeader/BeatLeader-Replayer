<script lang="ts">
  let {
    options,
    value,
    onchange,
    label,
  }: {
    options: { value: number; name: string; css: string }[];
    value: number | null;
    onchange: (value: number) => void;
    label?: string;
  } = $props();
</script>

<span class="segmented" class:mixed={value === null} aria-label={label}>
  {#each options as o (o.value)}
    <button class:active={value === o.value} onclick={() => onchange(o.value)}>
      <span class="swatch" style:background={o.css}></span>
      {o.name}
    </button>
  {/each}
</span>
