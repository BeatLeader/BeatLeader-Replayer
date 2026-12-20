<script lang="ts">
  import type { FieldRow, GizmoMode, GizmoSpace } from "./gizmo.ts";
  import type { Vec3 } from "./math.ts";

  let {
    rows,
    onrow,
    mode,
    space,
    onmode,
    onspace,
    disabled = false,
  }: {
    rows: FieldRow[];
    onrow: (index: number, value: Vec3) => void;
    mode: GizmoMode;
    space: GizmoSpace;
    onmode: (mode: GizmoMode) => void;
    onspace: (space: GizmoSpace) => void;
    disabled?: boolean;
  } = $props();

  const MODES: [GizmoMode, string, string][] = [
    ["translate", "Move", "W"],
    ["rotate", "Rotate", "E"],
    ["scale", "Scale", "R"],
  ];

  const SPACES: [GizmoSpace, string][] = [
    ["world", "World axes"],
    ["local", "Own axes"],
  ];

  function set(i: number, c: number, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.value === "" || input.validity.badInput) return;
    const n = +input.value;
    if (!Number.isFinite(n)) return;
    const v = [...rows[i].value] as Vec3;
    v[c] = n;
    onrow(i, v);
  }
</script>

<div class="ed-row">
  <span class="segmented">
    {#each MODES as [m, label, key] (m)}
      <button
        class:active={mode === m}
        onclick={() => onmode(m)}
        title={`${label} handles (${key})`}
      >
        {label} <span class="kbd">{key}</span>
      </button>
    {/each}
  </span>
  <span
    class="segmented"
    title="The handles' axes: the world's, or the object's own"
  >
    {#each SPACES as [sp, label] (sp)}
      <button class:active={space === sp} onclick={() => onspace(sp)}>
        {label}
      </button>
    {/each}
  </span>
</div>
<table
  class="xyz"
  title="Or drag a handle in the view; Ctrl snaps (0.1 m, 15°, 0.1)"
>
  <thead>
    <tr><th></th><th>x</th><th>y</th><th>z</th></tr>
  </thead>
  <tbody>
    {#each rows as r, i (r.label)}
      <tr>
        <th>{r.label} <span class="ed-hint">{r.unit}</span></th>
        {#each [0, 1, 2] as c (c)}
          <td>
            <input
              class="settingField"
              type="number"
              step={r.step}
              value={r.value[c]}
              {disabled}
              onchange={(e) => set(i, c, e)}
            />
          </td>
        {/each}
      </tr>
    {/each}
  </tbody>
</table>
