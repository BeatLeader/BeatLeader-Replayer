<script lang="ts">
  import type { Highlight } from "../panel.ts";
  import Row from "./Row.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Highlight;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  const lowered = $derived(item.aria[0].toLowerCase() + item.aria.slice(1));
  // the paints' inputs and the gradient editor: src/app/settings/notes.ts's, once the island is in
  const notes = $derived(panel.mounted ? (panel.views.notes ?? null) : null);
  const key = $derived(item.highlight);
  const color = $derived(notes ? panel.text(key + "Color") : undefined);
  const gradient = $derived(notes ? panel.text(key + "Gradient") : undefined);
  const stops = $derived(
    notes && gradient !== undefined ? notes.stops(gradient) : null,
  );
  const editing = $derived(!!notes && notes.view.editing === key);

  function setStops(next: string[]) {
    notes?.input(key + "Gradient", next.join(","));
  }
</script>

<Row {item} kind="hlRow" cat={item.cat}>
  <span class="hlPaint">
    <select
      id={key}
      class="settingSelect hlMode"
      aria-label={item.aria}
      {@attach panel.selectValue(key)}
    >
      {#each item.options as [value, text]}
        <option {value}>{text}</option>
      {/each}
    </select>
    <input
      type="color"
      id="{key}Color"
      class="hlColor"
      aria-label="{item.aria} color"
      value={color && /^#[0-9a-f]{6}$/i.test(color)
        ? color
        : notes
          ? String(panel.defaultValue(key + "Color"))
          : undefined}
      oninput={(event) =>
        notes?.input(key + "Color", event.currentTarget.value)}
    />
    <button
      type="button"
      class="hlSwatch"
      aria-label="Edit the {lowered} gradient"
      aria-expanded={notes ? (editing ? "true" : "false") : undefined}
      title={notes && gradient !== undefined
        ? `${notes.name(gradient)} (click to edit)`
        : undefined}
      style:background={notes && stops ? notes.css(stops) : undefined}
      onclick={() => notes?.toggle(key)}
    ></button>
    <input
      type="hidden"
      id="{key}Gradient"
      value={gradient}
      data-default-name={notes
        ? notes.name(String(panel.defaultValue(key + "Gradient")))
        : undefined}
    />
  </span>
</Row>
{#if editing && notes && stops}
  <div class="hlEditor">
    <div class="hlEditorTop">
      <select
        class="settingSelect hlPreset"
        aria-label="Gradient preset"
        onchange={(event) => {
          const preset = notes.presets.find(
            ([id]) => id === event.currentTarget.value,
          );
          if (preset) setStops(preset[2].split(","));
        }}
      >
        {#each [...notes.presets.map( ([id, name]) => [id, name] ), ["custom", "Custom"]] as [id, name] (id)}
          <option value={id} selected={id === notes.presetOf(stops)}>
            {name}
          </option>
        {/each}
      </select>
      <span class="hlEditorButtons">
        <button
          type="button"
          class="stepButton hlRemove"
          title="Remove the last stop"
          aria-label="Remove the last stop"
          disabled={stops.length <= notes.minStops}
          onclick={() =>
            stops.length > notes.minStops && setStops(stops.slice(0, -1))}
        >
          −
        </button><button
          type="button"
          class="stepButton hlAdd"
          title="Add a stop"
          aria-label="Add a stop"
          disabled={stops.length >= notes.maxStops}
          onclick={() =>
            stops.length < notes.maxStops &&
            setStops([...stops, stops[stops.length - 1]])}
        >
          +
        </button><button
          type="button"
          class="stepButton hlDone"
          title="Done"
          aria-label="Close the gradient editor"
          onclick={() => notes.close()}
        >
          ✓
        </button>
      </span>
    </div>
    <div class="hlStops">
      {#each stops as stop, k (k)}
        <input
          type="color"
          aria-label="Stop {k + 1}"
          value={stop}
          oninput={(event) => {
            const next = [...stops];
            next[k] = event.currentTarget.value;
            setStops(next);
          }}
        />
      {/each}
    </div>
    <div
      class="hlPreview"
      aria-hidden="true"
      style:background={notes.css(stops)}
    ></div>
  </div>
{/if}
