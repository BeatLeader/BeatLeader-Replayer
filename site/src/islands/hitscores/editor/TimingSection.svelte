<script lang="ts">
  import { timeDependenceText } from "../../../app/hud/hsv-edit.ts";
  import type { EditSession } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
  }

  let { session }: Props = $props();

  const offset = $derived(session.json.timeDependenceDecimalOffset ?? 2);
  const precision = $derived(session.json.timeDependenceDecimalPrecision ?? 1);
  const example = $derived(
    `A time dependency of 0.123 shows as ${timeDependenceText(session.json, 0.123)}`,
  );

  function set(
    key: "timeDependenceDecimalOffset" | "timeDependenceDecimalPrecision",
    value: string,
  ) {
    session.json[key] = Number(value);
    session.commit();
  }
</script>

<div class="hsvSection">
  <h4>How the time dependency number shows</h4>
  <div class="hsvRow">
    <span class="hsvCell">Scale</span><select
      class="settingSelect"
      disabled={session.readOnly}
      title="HSV timeDependenceDecimalOffset"
      onchange={(e) =>
        set("timeDependenceDecimalOffset", e.currentTarget.value)}
    >
      {#each [0, 1, 2, 3] as v}<option
          value={String(v)}
          selected={v === offset}
        >
          ×{Math.pow(10, v)}
        </option>{/each}
    </select><span class="hsvCell">Decimals</span><select
      class="settingSelect"
      disabled={session.readOnly}
      title="HSV timeDependenceDecimalPrecision"
      onchange={(e) =>
        set("timeDependenceDecimalPrecision", e.currentTarget.value)}
    >
      {#each [0, 1, 2, 3, 4] as v}<option
          value={String(v)}
          selected={v === precision}
        >
          {v}
        </option>{/each}
    </select>
  </div>
  <p class="hint">{example}</p>
</div>
