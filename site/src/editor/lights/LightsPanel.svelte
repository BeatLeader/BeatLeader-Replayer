<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Kind, Obj } from "../state/model.ts";
  import { EFFECTS, eventText, ROTATION_ANGLES } from "./basic.ts";
  import { lightLanes, laneKey, laneOf, partnerLane } from "./lanes.ts";
  import { addLightMirrored, addPreset } from "./lights.ts";
  import { environmentTitle } from "../labels.ts";
  import Inspector from "../panels/Inspector.svelte";
  import KeysPanel from "./KeysPanel.svelte";
  import SpreadPanel from "./SpreadPanel.svelte";
  import Swatches from "../controls/Swatches.svelte";
  import {
    deleteSelectedKeys,
    selectedKeys,
    selectedRefs,
  } from "./key-edits.ts";
  import { keyText } from "./track-read.ts";
  import { lightColorOptions, limitsOf } from "./groups.ts";
  import { trackUi } from "./track-ui.svelte.ts";
  import type { Prop } from "./keys.ts";
  import { docs } from "../wasm.ts";

  let { state: s }: { state: EditorState } = $props();

  const COLOR_PRESETS: [string, string, string][] = [
    ["on", "On", "All lights on"],
    ["off", "Off", "All lights off"],
    ["flash", "Flash", "A bright flash that settles over the length"],
    ["fade", "Fade", "On, then fading out over the length"],
    ["chase", "Chase", "The lights come on one after another"],
    ["chaseBack", "Chase back", "A chase from the other end"],
    ["centerOut", "From the middle", "A chase from the middle outwards"],
    ["alternate", "Alternate", "Every other light in the other color"],
    ["strobe", "Strobe", "Flickering for the length"],
    ["sparkle", "Sparkle", "A random half of the lights, one after another"],
  ];
  const ROTATION_PRESETS: [string, string, string][] = [
    ["sweep", "Sweep", "Turning to the angle over the length"],
    ["fan", "Fan", "The lights spread from 0° to the angle"],
    ["reset", "Reset", "Back to 0°"],
  ];
  const TRANSLATION_PRESETS: [string, string, string][] = [
    ["slide", "Slide", "Moving by the distance over the length"],
    ["reset", "Reset", "Back to the start"],
  ];
  const KINDS = [
    ["lightColor", "Color", "color"],
    ["lightRotation", "Rotation", "rotation"],
    ["lightTranslation", "Translation", "translation"],
  ] as const;
  type PresetKind = (typeof KINDS)[number][0];

  const lanes = $derived(lightLanes(s, s.laneFilter, false));
  const allLanes = $derived(lightLanes(s, "all", false));
  const lane = $derived(
    s.lightLane
      ? lanes.find((l) => l.key === laneKey(s.lightLane!))
      : undefined,
  );
  let presetKind: PresetKind = $state("lightColor");
  const presetKinds = $derived(
    lane?.group ? KINDS.filter(([, , k]) => lane.group!.kinds.includes(k)) : [],
  );
  const kindShown = $derived(
    presetKinds.some(([k]) => k === presetKind)
      ? presetKind
      : (presetKinds[0]?.[0] ?? "lightColor"),
  );
  const keySel = $derived(trackUi.keys.size ? selectedKeys(s) : []);
  const pk = $derived(lane?.kind === "track" ? kindShown : lane?.kind);
  const env = $derived(s.environment);
  const presets = $derived(
    pk === "lightColor"
      ? { list: COLOR_PRESETS, key: "colorPreset" as const }
      : pk === "lightRotation"
        ? { list: ROTATION_PRESETS, key: "rotationPreset" as const }
        : pk === "lightTranslation"
          ? { list: TRANSLATION_PRESETS, key: "translationPreset" as const }
          : null,
  );
  const mine = $derived(
    pk === "lightColor" || pk === "lightRotation" || pk === "lightTranslation"
      ? s.shared.presets[pk]
      : undefined,
  );
  const use = $derived(lane?.kind === "event" ? (lane.use ?? "other") : null);

  const selectedEvent = $derived.by(() => {
    if (s.selection.size !== 1) return null;
    const [kind, id] = [...s.selection][0].split(":");
    if (kind !== "event" && kind !== "boost") return null;
    const obj = s.find(kind as Kind, +id);
    return obj ? { kind: kind as Kind, obj } : null;
  });

  const LIST_MAX = 120;
  const many = $derived.by(() =>
    s.selection.size < 2
      ? null
      : s
          .selected()
          .sort(
            (a, b) => a.obj.b - b.obj.b || (a.obj.et ?? 0) - (b.obj.et ?? 0),
          ),
  );
  const laneName = (type: number) =>
    allLanes.find((l) => l.kind === "event" && l.type === type)?.label ??
    "Event";
  const describeItem = ({ kind, obj }: { kind: Kind; obj: Obj }) =>
    kind === "event"
      ? `${laneName(obj.et)} · beat ${+obj.b.toFixed(3)} · ${eventText(env, obj.et, obj.i, obj.f ?? 1)}`
      : kind === "boost"
        ? `Boost ${obj.o ? "on" : "off"} · beat ${+obj.b.toFixed(3)}`
        : `beat ${+obj.b.toFixed(3)}`;

  const mirrorLane = $derived(lane ? partnerLane(lane, allLanes) : undefined);
  const axes = $derived(
    !lane?.group
      ? []
      : pk === "lightRotation"
        ? lane.group.rotation
        : lane.group.translation.map((t) => t.axis),
  );
  const axis = $derived(
    axes.includes("xyz"[s.preset.axis]) || !axes.length
      ? s.preset.axis
      : "xyz".indexOf(axes[0]),
  );
  const amountLimits = $derived(
    lane?.group && pk === "lightTranslation"
      ? limitsOf(lane.group, `translation${"XYZ"[axis]}` as Prop)
      : undefined,
  );
  // the event's -1 … 1 spans the group's limits
  const metres = $derived(
    amountLimits ? (amountLimits[1] - amountLimits[0]) / 2 : 1,
  );

  function addAtCursor() {
    if (!lane) return;
    const b = s.snapBeat(s.beat);
    if (lane.kind === "track")
      s.selection = new Set(addPreset(s, kindShown, lane.group!, b));
    else s.selection = new Set(addLightMirrored(s, lane, b));
  }

  function saveKeysAsPreset() {
    const editor = s.editor;
    const refs = selectedRefs();
    if (!editor || !refs.length) return;
    const parts = docs.copyKeys(editor, refs);
    for (const p of parts) if (p.items[0]) s.saveAsPreset(p.kind, p.items[0]);
  }
</script>

<h2 title={s.environmentName}>
  {environmentTitle(s.environmentName) || "No environment"}
</h2>
<div class="ed-row">
  <label for="lane-pick">Lane</label>
  <select
    class="settingSelect"
    id="lane-pick"
    style="max-width:220px"
    value={lane?.key ?? ""}
    onchange={(e) => {
      const l = allLanes.find(
        (x) => x.key === (e.target as HTMLSelectElement).value,
      );
      if (l) s.lightLane = laneOf(l);
      if (l && s.laneFilter === "used" && !l.objects.length)
        s.laneFilter = "all";
    }}
  >
    <option value="" disabled>pick a lane…</option>
    {#each allLanes as l (l.key)}
      <option value={l.key}>
        {l.label}{l.objects.length ? "" : " · unused"}
      </option>
    {/each}
  </select>
  <label title="The timeline shows only the lanes this map uses">
    <span class="switch">
      <input
        type="checkbox"
        checked={s.laneFilter === "used"}
        onchange={(e) =>
          (s.laneFilter = (e.target as HTMLInputElement).checked
            ? "used"
            : "all")}
      /><span class="slider"></span>
    </span>
    in use only
  </label>
</div>

{#if lane?.kind === "track"}
  <KeysPanel state={s} group={lane.group!} />
{/if}

{#if keySel.length}
  <h2 title="Shift+← → moves them by the snap">
    {keySel.length} key{keySel.length === 1 ? "" : "s"} selected
  </h2>
  <div class="ed-row">
    <button
      class="settingButton"
      onclick={() => s.copySelected()}
      title="Copy (Ctrl+C). Ctrl+V pastes at the cursor, Ctrl+Shift+V onto the picked lane"
    >
      <Icon name="copy" /> Copy
    </button>
    <button
      class="settingButton"
      onclick={saveKeysAsPreset}
      title="Keep these keys as your own preset: Add then puts a copy at the cursor"
    >
      <Icon name="star" /> Save as my preset
    </button>
    <button
      class="settingButton"
      onclick={() => deleteSelectedKeys(s)}
      title="Delete"
    >
      <Icon name="trash-can" /> Delete
    </button>
  </div>
  {#if keySel.length > 1}
    <ol class="sel-list">
      {#each keySel.slice(0, LIST_MAX) as { group, key } (`${key.kind}:${key.id}:${key.box}:${key.event}`)}
        <li>{group.name} · {keyText(key, group)}</li>
      {/each}
    </ol>
  {/if}
  {#if keySel.some(({ group }) => group.count > 1)}
    <h2
      title="Which lights the selected keys drive, in what order, and how they spread over them"
    >
      Lights and spread
    </h2>
    <SpreadPanel state={s} keys={keySel} />
  {/if}
{/if}

{#if selectedEvent}
  <h2>Selected event</h2>
  <Inspector state={s} kind={selectedEvent.kind} obj={selectedEvent.obj} />
{:else if many}
  <h2 title="Shift+← → moves them by the snap">{many.length} selected</h2>
  <div class="ed-row">
    <button
      class="settingButton"
      onclick={() => s.copySelected()}
      title="Copy (Ctrl+C)"
    >
      <Icon name="copy" /> Copy
    </button>
    <button
      class="settingButton"
      onclick={() => s.paste()}
      title="Paste at the cursor (Ctrl+V)"
    >
      Paste
    </button>
    <button
      class="settingButton"
      onclick={() => s.removeSelected()}
      title="Delete"
    >
      <Icon name="trash-can" /> Delete
    </button>
  </div>
  <ol class="sel-list">
    {#each many.slice(0, LIST_MAX) as item (`${item.kind}:${item.obj.id}`)}
      <li>{describeItem(item)}</li>
    {/each}
  </ol>
  {#if many.length > LIST_MAX}
    <p class="ed-hint">…and {many.length - LIST_MAX} more.</p>
  {/if}
{/if}

{#if lane}
  <h2>Add</h2>
  {#if lane.kind === "track" && presetKinds.length > 1}
    <div class="ed-row">
      <span class="segmented">
        {#each presetKinds as [k, name] (k)}
          <button
            class:active={kindShown === k}
            onclick={() => (presetKind = k)}
          >
            {name}
          </button>
        {/each}
      </span>
    </div>
  {/if}
  {#if presets}
    <div class="ed-row">
      <span class="segmented wrap">
        {#each presets.list as [name, label, help] (name)}
          <button
            class:active={s.preset[presets.key] === name}
            onclick={() => (s.preset[presets.key] = name)}
            title={help}
          >
            {label}
          </button>
        {/each}
        {#if mine}
          <button
            class:active={s.preset[presets.key] === "mine"}
            onclick={() => (s.preset[presets.key] = "mine")}
            title="Your saved preset (Save as my preset on selected keys)"
          >
            Mine
          </button>
        {/if}
      </span>
    </div>
  {:else if use === "light"}
    <div class="ed-row">
      <span class="segmented wrap">
        {#each EFFECTS as [effect, label, help] (effect)}
          <button
            class:active={s.preset.eventEffect === effect}
            onclick={() => (s.preset.eventEffect = effect)}
            title={help}
          >
            {label}
          </button>
        {/each}
      </span>
    </div>
  {:else if lane.kind === "boost"}
    <p
      class="ed-hint"
      title="The boost colors stay on until the next boost event turns them off"
    >
      Toggles the boost colors.
    </p>
  {/if}

  {#if pk === "lightColor" || (use === "light" && s.preset.eventEffect !== "off")}
    <div class="ed-row">
      <span class="label">Color</span>
      <Swatches
        options={lightColorOptions(s)}
        value={s.preset.color}
        onchange={(c) => (s.preset.color = c)}
        label="Color"
      />
    </div>
    <div class="ed-row">
      <label for="l-bright">Brightness</label>
      <input
        class="settingField short"
        id="l-bright"
        type="number"
        min="0"
        step="0.1"
        bind:value={s.preset.brightness}
      />
    </div>
  {/if}
  {#if pk === "lightRotation" || pk === "lightTranslation"}
    <div class="ed-row">
      <span class="label">Axis</span>
      <span class="segmented">
        {#each ["x", "y", "z"] as name, i (name)}
          {@const allowed = axes.includes(name)}
          <button
            class:active={axis === i}
            disabled={!allowed}
            onclick={() => (s.preset.axis = i)}
            title={allowed
              ? undefined
              : "This group does not move on this axis"}
          >
            {name.toUpperCase()}
          </button>
        {/each}
      </span>
    </div>
    <div class="ed-row">
      <label for="l-amount">
        {pk === "lightRotation" ? "Angle" : "Distance"}
      </label>
      {#if pk === "lightRotation"}
        <input
          class="settingField short"
          id="l-amount"
          type="number"
          step="15"
          bind:value={s.preset.amount}
        />
        <span>°</span>
      {:else}
        <input
          class="settingField short"
          id="l-amount"
          type="number"
          step="0.5"
          value={+(s.preset.distance * metres).toFixed(3)}
          onchange={(e) =>
            (s.preset.distance =
              +(e.target as HTMLInputElement).value / metres)}
          title={amountLimits
            ? `This group moves from ${amountLimits[0]} m to ${amountLimits[1]} m`
            : undefined}
        />
        <span>m</span>
      {/if}
    </div>
  {/if}
  {#if use === "speed"}
    <div class="ed-row">
      <label for="l-speed">Speed</label>
      <input
        class="settingField short"
        id="l-speed"
        type="number"
        min="0"
        max="20"
        step="1"
        bind:value={s.preset.speed}
      />
    </div>
  {:else if use === "rotation"}
    <div class="ed-row">
      <label for="l-rot">Angle</label>
      <select class="settingSelect" id="l-rot" bind:value={s.preset.rotation}>
        {#each ROTATION_ANGLES as a, i (i)}
          <option value={i}>{a}°</option>
        {/each}
      </select>
    </div>
  {/if}
  {#if lane.kind === "track"}
    <div class="ed-row">
      <label for="l-len">Length</label>
      <input
        class="settingField short"
        id="l-len"
        type="number"
        min="0.125"
        step="0.25"
        bind:value={s.preset.length}
      />
      <span>beats</span>
    </div>
  {/if}
  {#if mirrorLane}
    <label title="Adds the same to the lane on the other side">
      <span class="switch">
        <input type="checkbox" bind:checked={s.mirrorLights} /><span
          class="slider"
        ></span>
      </span>
      Also on {mirrorLane.label}
    </label>
  {/if}
  <div class="ed-row">
    <button
      class="settingButton primary"
      onclick={addAtCursor}
      title={lane.kind === "track"
        ? "Adds keys at the cursor; they come selected"
        : "Or click the lane in the timeline"}
    >
      <Icon name="plus" /> Add at beat {+s.snapBeat(s.beat).toFixed(3)}
    </button>
    <button
      class="settingButton"
      onclick={() => s.pasteIntoLane()}
      title="Paste what you copied onto this lane at the cursor (Ctrl+Shift+V)"
    >
      Paste here
    </button>
  </div>
{:else}
  <p class="ed-hint">Pick a lane: click its name in the timeline.</p>
{/if}
