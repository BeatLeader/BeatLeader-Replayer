<script lang="ts" module>
  import { editorClass } from "../wasm.ts";

  const W = 28;
  const H = 18;
  const PAD = 3;
  const cache = new Map<number, string>();

  // the game's easing (bsr-game Interpolate)
  function path(ease: number): string {
    let d = cache.get(ease);
    if (d === undefined) {
      let ys: number[];
      try {
        ys = [...editorClass().easeCurve(ease, 32)];
      } catch {
        ys = [0, 1];
      }
      const x = (i: number) => PAD + ((W - 2 * PAD) * i) / (ys.length - 1);
      const y = (v: number) => H - PAD - (H - 2 * PAD) * v;
      d = ys
        .map((v, i) => `${i ? "L" : "M"}${x(i).toFixed(1)} ${y(v).toFixed(1)}`)
        .join("");
      cache.set(ease, d);
    }
    return d;
  }
</script>

<script lang="ts">
  let { ease }: { ease: number | "hold" | null } = $props();
</script>

{#if ease !== null}
  <svg class="ease-curve" width={W} height={H} aria-hidden="true">
    <path
      d={ease === "hold" ? `M${PAD} ${H - PAD}H${W - PAD}V${PAD}` : path(ease)}
    />
  </svg>
{/if}
