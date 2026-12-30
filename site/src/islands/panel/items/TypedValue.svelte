<script lang="ts">
  import { tick } from "svelte";

  interface Props {
    id: string;
    label: string;
    value: string;
    unit: string;
    min?: number;
    max?: number;
    step: number;
    disabled?: boolean;
    enter: (value: number) => void;
  }

  let {
    id,
    label,
    value,
    unit,
    min = -Infinity,
    max = Infinity,
    step,
    disabled,
    enter,
  }: Props = $props();

  // Shows the value kept: a typed one may be out of range, or no number.
  async function change(input: HTMLInputElement) {
    const typed = input.valueAsNumber;
    if (Number.isFinite(typed)) enter(Math.min(max, Math.max(min, typed)));
    await tick();
    input.value = value;
  }
</script>

<!-- a range's value, typed as well as slid -->
<span class="rowValue typedValue">
  <input
    {id}
    type="number"
    aria-label={label}
    {value}
    placeholder={Number.isFinite(parseFloat(value)) ? undefined : value}
    {step}
    {disabled}
    onchange={(event) => change(event.currentTarget)}
  />{unit}
</span>
