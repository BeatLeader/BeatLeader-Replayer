<script lang="ts">
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Kind, NumberField, Obj } from "../state/model.ts";
  import {
    angleOf,
    angleValue,
    EFFECTS,
    lightOf,
    lightValue,
    ROTATION_ANGLES,
    useOf,
    type Effect,
  } from "../lights/basic.ts";
  import DirectionPick from "../controls/DirectionPick.svelte";
  import { COLUMNS, ROWS } from "../labels.ts";
  import { basicName } from "../lights/lanes.ts";
  import PlacePick from "../controls/PlacePick.svelte";
  import Swatches from "../controls/Swatches.svelte";
  import { lightColorOptions } from "../lights/groups.ts";

  let {
    state: s,
    kind,
    obj,
  }: { state: EditorState; kind: Kind; obj: Obj } = $props();

  const NOTE_COLORS = [
    { value: 0, name: "Red", css: "var(--red)" },
    { value: 1, name: "Blue", css: "var(--blue)" },
  ];
  const noteColor = $derived(obj.c === 0 ? "var(--red)" : "var(--blue)");
  const use = $derived(kind === "event" ? useOf(s.environment, obj.et) : null);
  const light = $derived(use === "light" ? lightOf(obj.i) : null);

  function set(patch: Partial<Obj>, label: string) {
    if (Object.values(patch).some((v) => Number.isNaN(v))) return;
    s.update(kind, { ...obj, ...patch }, label);
  }
  const num = (e: Event) => +(e.target as HTMLInputElement).value;
  const step = $derived(1 / s.snap);
</script>

{#snippet beatField(key: NumberField, label: string)}
  <div class="ed-row">
    <label for={`f-${key}`}>{label}</label>
    <input
      class="settingField"
      id={`f-${key}`}
      type="number"
      {step}
      value={obj[key]}
      onchange={(e) => set({ [key]: num(e) }, `Change ${label.toLowerCase()}`)}
    />
  </div>
{/snippet}

{#snippet noteColorRow()}
  <div class="ed-row">
    <span class="label">Color</span>
    <Swatches
      options={NOTE_COLORS}
      value={obj.c}
      onchange={(c) => set({ c }, "Change color")}
      label="Color"
    />
  </div>
{/snippet}

{#snippet placeRow(
  xKey: NumberField,
  yKey: NumberField,
  dKey: NumberField | null,
  label: string,
)}
  <div class="ed-row">
    <span class="label">{label}</span>
    <PlacePick
      x={obj[xKey]}
      y={obj[yKey]}
      color={kind === "bomb" ? "var(--faint)" : noteColor}
      onchange={(x, y) => set({ [xKey]: x, [yKey]: y }, "Move")}
      {label}
    />
    {#if dKey}
      <DirectionPick
        value={obj[dKey]}
        onchange={(d) => set({ [dKey]: d }, "Change direction")}
        label="Direction"
      />
    {/if}
  </div>
{/snippet}

<div class="box">
  {#if kind === "note"}
    {@render beatField("b", "Beat")}
    {@render noteColorRow()}
    {@render placeRow("x", "y", "d", "Place")}
    <div class="ed-row">
      <label for="f-a" title="Turns the arrow from its direction">Angle</label>
      <input
        class="settingField short"
        id="f-a"
        type="number"
        step="15"
        value={obj.a ?? 0}
        onchange={(e) => set({ a: num(e) }, "Change angle")}
      />
      <span>°</span>
    </div>
  {:else if kind === "bomb"}
    {@render beatField("b", "Beat")}
    {@render placeRow("x", "y", null, "Place")}
  {:else if kind === "wall"}
    {@render beatField("b", "Beat")}
    <div class="ed-row">
      <label for="f-d">Length</label>
      <input
        class="settingField short"
        id="f-d"
        type="number"
        {step}
        value={obj.d}
        onchange={(e) => set({ d: num(e) }, "Change length")}
      />
      <span>beats</span>
    </div>
    <div class="ed-row">
      <label for="f-x">Column</label>
      <select
        class="settingSelect"
        id="f-x"
        value={obj.x}
        onchange={(e) => set({ x: num(e) }, "Change column")}
      >
        {#if obj.x < 0 || obj.x > 3}<option value={obj.x}>
            {obj.x + 1}
          </option>{/if}
        {#each COLUMNS as name, i (i)}<option value={i}>{name}</option>{/each}
      </select>
      <label for="f-w" class="inline">Width</label>
      <input
        class="settingField short"
        id="f-w"
        type="number"
        step="1"
        value={obj.w}
        onchange={(e) => set({ w: num(e) }, "Change width")}
      />
    </div>
    <div class="ed-row">
      <label for="f-y">From row</label>
      <select
        class="settingSelect"
        id="f-y"
        value={obj.y}
        onchange={(e) => set({ y: num(e) }, "Change row")}
      >
        {#if obj.y < 0 || obj.y > 2}<option value={obj.y}>
            {obj.y + 1}
          </option>{/if}
        {#each ROWS as name, i (i)}<option value={i}>{name}</option>{/each}
      </select>
      <label
        for="f-h"
        class="inline"
        title="In rows: 1 to 5 (the top row is 3)"
      >
        Height
      </label>
      <input
        class="settingField short"
        id="f-h"
        type="number"
        step="1"
        value={obj.h}
        onchange={(e) => set({ h: num(e) }, "Change height")}
      />
    </div>
  {:else if kind === "arc" || kind === "chain"}
    {@render noteColorRow()}
    {@render beatField("b", "Head beat")}
    {@render placeRow("x", "y", "d", "Head")}
    {#if kind === "arc"}
      <div class="ed-row">
        <label
          for="f-mu"
          title="How far the arc leaves the head before turning"
        >
          Head curve
        </label>
        <input
          class="settingField short"
          id="f-mu"
          type="number"
          step="0.1"
          value={obj.mu}
          onchange={(e) => set({ mu: num(e) }, "Change head curve")}
        />
      </div>
    {/if}
    {@render beatField("tb", "Tail beat")}
    {@render placeRow("tx", "ty", kind === "arc" ? "tc" : null, "Tail")}
    {#if kind === "arc"}
      <div class="ed-row">
        <label for="f-tmu" title="How far the arc comes in before the tail">
          Tail curve
        </label>
        <input
          class="settingField short"
          id="f-tmu"
          type="number"
          step="0.1"
          value={obj.tmu}
          onchange={(e) => set({ tmu: num(e) }, "Change tail curve")}
        />
      </div>
      <div class="ed-row">
        <span class="label" title="Which way the middle of the arc bends">
          Bend
        </span>
        <span class="segmented">
          {#each ["Straight", "Clockwise", "Counter-clockwise"] as name, i (i)}
            <button
              class:active={obj.m === i}
              onclick={() => set({ m: i }, "Change bend")}
            >
              {name}
            </button>
          {/each}
        </span>
      </div>
    {:else}
      <div class="ed-row">
        <label for="f-sc" title="Links, the head included">Links</label>
        <input
          class="settingField short"
          id="f-sc"
          type="number"
          min="1"
          step="1"
          value={obj.sc}
          onchange={(e) => set({ sc: num(e) }, "Change links")}
        />
        <label
          for="f-s"
          class="inline"
          title="How much of the way to the tail the links reach (1: all of it)"
        >
          Squish
        </label>
        <input
          class="settingField short"
          id="f-s"
          type="number"
          step="0.1"
          value={obj.s}
          onchange={(e) => set({ s: num(e) }, "Change squish")}
        />
      </div>
    {/if}
  {:else if kind === "event"}
    <div class="ed-row">
      <span class="label">Lane</span>
      <span>{basicName(s.environment, obj.et)}</span>
    </div>
    {@render beatField("b", "Beat")}
    {#if use === "light" && light}
      <div class="ed-row">
        <span class="label">Effect</span>
        <span class="segmented wrap">
          {#each EFFECTS as [effect, label, help] (effect)}
            <button
              class:active={light.effect === effect}
              title={help}
              onclick={() =>
                set(
                  { i: lightValue(light.color, effect as Effect) },
                  "Change effect",
                )}
            >
              {label}
            </button>
          {/each}
        </span>
      </div>
      {#if light.effect !== "off"}
        <div class="ed-row">
          <span class="label">Color</span>
          <Swatches
            options={lightColorOptions(s)}
            value={light.color}
            onchange={(c) =>
              set({ i: lightValue(c, light.effect) }, "Change color")}
            label="Color"
          />
        </div>
        <div class="ed-row">
          <label for="f-f">Brightness</label>
          <input
            class="settingField short"
            id="f-f"
            type="number"
            min="0"
            step="0.1"
            value={obj.f ?? 1}
            onchange={(e) => set({ f: num(e) }, "Change brightness")}
          />
        </div>
      {/if}
    {:else if use === "speed"}
      <div class="ed-row">
        <label for="f-i">Speed</label>
        <input
          class="settingField short"
          id="f-i"
          type="number"
          min="0"
          step="1"
          value={obj.i}
          onchange={(e) => set({ i: Math.round(num(e)) }, "Change speed")}
        />
      </div>
    {:else if use === "rotation" && angleOf(obj.i) !== null}
      <div class="ed-row">
        <label for="f-i">Angle</label>
        <select
          class="settingSelect"
          id="f-i"
          value={angleOf(obj.i)}
          onchange={(e) => set({ i: angleValue(num(e)) }, "Change angle")}
        >
          {#each ROTATION_ANGLES as a (a)}<option value={a}>{a}°</option>{/each}
        </select>
      </div>
    {:else if use !== "ring"}
      <div class="ed-row">
        <label
          for="f-i"
          title="What the number does depends on the environment's object"
        >
          Value
        </label>
        <input
          class="settingField short"
          id="f-i"
          type="number"
          step="1"
          value={obj.i}
          onchange={(e) => set({ i: num(e) }, "Change value")}
        />
      </div>
    {/if}
  {:else if kind === "boost"}
    {@render beatField("b", "Beat")}
    <label>
      <span class="switch">
        <input
          type="checkbox"
          checked={!!obj.o}
          onchange={(e) =>
            set({ o: (e.target as HTMLInputElement).checked }, "Change boost")}
        /><span class="slider"></span>
      </span>
      Boost colors on
    </label>
  {:else if kind === "bpm"}
    {@render beatField("b", "Beat")}
    <div class="ed-row">
      <label for="f-m">BPM</label>
      <input
        class="settingField short"
        id="f-m"
        type="number"
        step="0.01"
        value={obj.m}
        onchange={(e) => set({ m: num(e) }, "Change BPM")}
      />
    </div>
  {:else if kind === "rotation"}
    {@render beatField("b", "Beat")}
    <div class="ed-row">
      <span
        class="label"
        title="Early: the objects at this beat turn too. Late: from after them"
      >
        Timing
      </span>
      <span class="segmented">
        {#each ["Early", "Late"] as name, i (i)}
          <button
            class:active={obj.e === i}
            onclick={() => set({ e: i }, "Change timing")}
          >
            {name}
          </button>
        {/each}
      </span>
    </div>
    <div class="ed-row">
      <label for="f-r">Angle</label>
      <input
        class="settingField short"
        id="f-r"
        type="number"
        step="15"
        value={obj.r}
        onchange={(e) => set({ r: num(e) }, "Change angle")}
      />
      <span>°</span>
    </div>
  {:else}
    {@render beatField("b", "Beat")}
  {/if}
  {#if obj.customData}
    <p
      class="ed-hint"
      title="Chroma / Noodle data on this object stays as it is"
    >
      Mod data kept.
    </p>
  {/if}
</div>
