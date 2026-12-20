<script lang="ts">
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Kind, Obj } from "../state/model.ts";
  import { ARROWS, DIRECTIONS } from "../labels.ts";

  let { state: s }: { state: EditorState } = $props();
  const SHOWN = 60;
  const KIND_WORDS: Record<string, string> = {
    wall: "wall",
    arc: "arc",
    chain: "chain",
    event: "light event",
    boost: "boost",
    bpm: "BPM change",
    rotation: "rotation",
  };

  const items = $derived(
    s
      .selected()
      .filter((i) => i.kind === "note" || i.kind === "bomb")
      .sort((a, b) => a.obj.b - b.obj.b || a.obj.x - b.obj.x),
  );
  const others = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const { kind } of s.selected())
      if (kind !== "note" && kind !== "bomb")
        counts.set(kind, (counts.get(kind) ?? 0) + 1);
    return [...counts].map(
      ([k, n]) => `${n} ${KIND_WORDS[k] ?? k}${n > 1 ? "s" : ""}`,
    );
  });

  const NAMES: Record<string, string> = {
    b: "beat",
    x: "column",
    y: "row",
    d: "direction",
    a: "angle",
  };
  function set(kind: Kind, obj: Obj, key: string, value: number) {
    if (Number.isNaN(value)) return;
    s.update(kind, { ...obj, [key]: value }, `Change ${NAMES[key] ?? key}`);
  }
  const value = (e: Event) => +(e.target as HTMLInputElement).value;
</script>

<div class="box sel-table">
  <table>
    <thead>
      <tr>
        <th style="width:22px"></th>
        <th style="width:30%">beat</th>
        <th title="Column: 1 is the left">col</th>
        <th title="Row: 1 is the bottom">row</th>
        <th title="Direction">dir</th>
        <th title="Angle offset (°)">angle</th>
      </tr>
    </thead>
    <tbody>
      {#each items.slice(0, SHOWN) as { kind, obj } (kind + obj.id)}
        <tr>
          <td>
            <span
              class="swatch"
              style:background={kind === "bomb"
                ? "#2b2b33"
                : obj.c === 0
                  ? "var(--red)"
                  : "var(--blue)"}
              title={kind === "bomb"
                ? "Bomb"
                : obj.c === 0
                  ? "Red note"
                  : "Blue note"}
            ></span>
          </td>
          <td>
            <input
              class="settingField"
              type="number"
              step={1 / s.snap}
              value={obj.b}
              onchange={(e) => set(kind, obj, "b", value(e))}
            />
          </td>
          <td>
            <select
              class="settingSelect"
              value={obj.x}
              onchange={(e) => set(kind, obj, "x", value(e))}
            >
              {#each [1, 2, 3, 4] as name, i (i)}<option value={i}>
                  {name}
                </option>{/each}
            </select>
          </td>
          <td>
            <select
              class="settingSelect"
              value={obj.y}
              onchange={(e) => set(kind, obj, "y", value(e))}
            >
              {#each [1, 2, 3] as name, i (i)}<option value={i}>
                  {name}
                </option>{/each}
            </select>
          </td>
          {#if kind === "note"}
            <td>
              <select
                class="settingSelect"
                value={obj.d}
                onchange={(e) => set(kind, obj, "d", value(e))}
              >
                {#each ARROWS as glyph, i (i)}<option
                    value={i}
                    title={DIRECTIONS[i]}
                  >
                    {glyph}
                  </option>{/each}
              </select>
            </td>
            <td>
              <input
                class="settingField"
                type="number"
                step="15"
                value={obj.a ?? 0}
                onchange={(e) => set(kind, obj, "a", value(e))}
              />
            </td>
          {:else}
            <td></td><td></td>
          {/if}
        </tr>
      {/each}
    </tbody>
  </table>
  {#if items.length > SHOWN}
    <p class="ed-hint">and {items.length - SHOWN} more notes and bombs</p>
  {/if}
  {#if others.length}
    <p class="ed-hint">
      Also selected: {others.join(", ")}.
    </p>
  {/if}
</div>
