<script lang="ts">
  import type { Input } from "../../app/reesabers/types.ts";

  interface Props {
    spec: Input;
    value: number;
    onchange: (value: number) => void;
  }

  // A slider over the mod's slider range and a typed value over its field range; a value past the slider widens it.
  let { spec, value, onchange }: Props = $props();

  const k = $derived(spec.percent ? 100 : 1);
  const step = $derived(spec.percent ? "1" : "0.01");
  const show = (v: number) =>
    spec.percent
      ? String(Math.round(v * k))
      : (Math.round(v * 100) / 100).toString();

  // the value as stored, unless the control has the focus (a slider being dragged)
  const shown = (text: string) => (el: HTMLInputElement) => {
    if (document.activeElement !== el) el.value = text;
  };

  // the value in the field's range; the field shows it so
  function set(v: number, field?: HTMLInputElement) {
    if (!Number.isFinite(v)) return;
    const kept = Math.min(spec.field[1], Math.max(spec.field[0], v));
    if (field) field.value = show(kept);
    onchange(kept);
  }
</script>

<div class="row range">
  <span class="rowLabel">{spec.label}</span><input
    type="range"
    class="settingRange"
    min={String(Math.min(spec.slider[0], value) * k)}
    max={String(Math.max(spec.slider[1], value) * k)}
    {step}
    aria-label={spec.label}
    {@attach shown(String(value * k))}
    oninput={(e) => set(parseFloat(e.currentTarget.value) / k)}
  /><span class="rsValue">
    <input
      type="number"
      class="rsNumber"
      min={String(spec.field[0] * k)}
      max={String(spec.field[1] * k)}
      {step}
      value={show(value)}
      aria-label={`${spec.label} value`}
      onchange={(e) =>
        set(parseFloat(e.currentTarget.value) / k, e.currentTarget)}
    />{#if spec.percent}<span class="rsUnit">%</span>{/if}
  </span>
</div>
